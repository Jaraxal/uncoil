//! Embeds every device file: `devices/*.toml` and `devices/experimental/*.toml`, sorted by path, so a new
//! device needs no Rust edit. Comments and blank lines are dropped on the way in (about a third of the
//! text), then everything is deflated as one blob (about a seventh of the stripped text; the daemon carries
//! every file). Generates `$OUT_DIR/builtin_devices.bin` (the blob) and `$OUT_DIR/builtin_devices.rs` with
//! `BUILTIN_BLOB`, `BUILTIN_LEN` (inflated size) and `BUILTIN_INDEX: &[(&str, usize, usize)]`
//! (path, start, end into the inflated text).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let root = manifest.join("..").join("..");
    emit_build_info(&root);
    let mut files: Vec<(String, PathBuf)> = vec![];
    // Cargo scans a directory recursively, so this also re-runs when devices/experimental/ (or a file in
    // it) appears, changes or goes away. A missing path would make the script run on every build.
    println!("cargo:rerun-if-changed={}", root.join("devices").display());
    for sub in ["devices", "devices/experimental"] {
        let dir = root.join(sub);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("toml") {
                let name = p.file_name().and_then(|n| n.to_str()).expect("device file names are UTF-8");
                files.push((format!("{sub}/{name}"), p.clone()));
            }
        }
    }
    files.sort();
    let mut text = String::new();
    let mut index = String::from("const BUILTIN_INDEX: &[(&str, usize, usize)] = &[\n");
    for (name, path) in &files {
        let src = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let start = text.len();
        text.push_str(&strip_comments(&src));
        index.push_str(&format!("    ({name:?}, {start}, {}),\n", text.len()));
    }
    index.push_str("];\n");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let blob = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 10);
    std::fs::write(out_dir.join("builtin_devices.bin"), blob).expect("write builtin_devices.bin");
    let mut out = String::from("/// Every device file compiled in, without comments, deflated as one blob.\n");
    out.push_str("const BUILTIN_BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/builtin_devices.bin\"));\n");
    out.push_str(&format!("const BUILTIN_LEN: usize = {};\n", text.len()));
    out.push_str(&index);
    std::fs::write(Path::new(&out_dir).join("builtin_devices.rs"), out).expect("write builtin_devices.rs");
}

fn emit_build_info(root: &Path) {
    for var in ["UNCOIL_BUILD_COMMIT", "UNCOIL_BUILD_DATE", "SOURCE_DATE_EPOCH"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    let git_dirs = resolve_git_dirs(root);
    if let Some((git_dir, common_dir)) = &git_dirs {
        let head = git_dir.join("HEAD");
        if head.exists() {
            println!("cargo:rerun-if-changed={}", head.display());
            if let Ok(content) = std::fs::read_to_string(&head) {
                if let Some(ref_rel) = content.trim().strip_prefix("ref:") {
                    let ref_rel = ref_rel.trim();
                    for candidate in [git_dir.join(ref_rel), common_dir.join(ref_rel), common_dir.join("packed-refs")] {
                        if candidate.exists() {
                            println!("cargo:rerun-if-changed={}", candidate.display());
                        }
                    }
                }
            }
        }
    }
    let raw_commit = non_empty_env("UNCOIL_BUILD_COMMIT")
        .or_else(|| git_short_commit(root))
        .or_else(|| git_dirs.as_ref().and_then(|(g, c)| read_head_commit(g, c)))
        .unwrap_or_default();
    let commit = sanitize_commit(&raw_commit);
    let date = non_empty_env("UNCOIL_BUILD_DATE")
        .or_else(|| non_empty_env("SOURCE_DATE_EPOCH").and_then(|s| s.parse::<u64>().ok()).map(utc_date_from_unix))
        .unwrap_or_else(|| {
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            utc_date_from_unix(secs)
        });
    println!("cargo:rustc-env=UNCOIL_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=UNCOIL_BUILD_DATE={date}");
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn resolve_git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        println!("cargo:rerun-if-changed={}", dot_git.display());
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let raw = text.lines().find_map(|l| l.trim().strip_prefix("gitdir:"))?.trim();
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            p
        } else {
            root.join(p)
        }
    } else {
        return None;
    };
    let commondir_file = git_dir.join("commondir");
    let common_dir = if commondir_file.is_file() {
        let raw = std::fs::read_to_string(&commondir_file).ok()?;
        let p = PathBuf::from(raw.trim());
        if p.is_absolute() {
            p
        } else {
            git_dir.join(p)
        }
    } else {
        git_dir.clone()
    };
    Some((git_dir, common_dir))
}

fn git_short_commit(root: &Path) -> Option<String> {
    let out =
        Command::new("git").args(["-C", &root.to_string_lossy(), "rev-parse", "--short=7", "HEAD"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_head_commit(git_dir: &Path, common_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let trimmed = head.trim();
    let sha = if let Some(ref_rel) = trimmed.strip_prefix("ref:") {
        let ref_rel = ref_rel.trim();
        std::fs::read_to_string(git_dir.join(ref_rel))
            .ok()
            .or_else(|| std::fs::read_to_string(common_dir.join(ref_rel)).ok())
            .map(|s| s.trim().to_string())
            .or_else(|| {
                let packed = std::fs::read_to_string(common_dir.join("packed-refs")).ok()?;
                packed.lines().find_map(|line| {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
                        return None;
                    }
                    let (hash, name) = line.split_once(' ')?;
                    (name.trim() == ref_rel).then(|| hash.trim().to_string())
                })
            })?
    } else {
        trimmed.to_string()
    };
    let short: String = sha.chars().take(7).collect();
    (!short.is_empty()).then_some(short)
}

fn sanitize_commit(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() || s.len() > 12 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return String::new();
    }
    s.to_ascii_lowercase()
}

/// Format Unix timestamp (seconds) as UTC `YYYY-MM-DD` (Howard Hinnant's civil-from-days formula).
fn utc_date_from_unix(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Drop TOML comments, trailing spaces and blank lines. A `#` inside a quoted string is kept; a line that
/// opens or closes a multi-line string is copied as it is, and so is everything inside one.
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut in_multiline = false;
    for line in src.lines() {
        let toggles = line.matches("\"\"\"").count() + line.matches("'''").count();
        if in_multiline || toggles > 0 {
            out.push_str(line);
            out.push('\n');
            in_multiline ^= toggles % 2 == 1;
            continue;
        }
        let mut cut = line.len();
        let mut quote: Option<char> = None;
        let mut escaped = false;
        for (i, c) in line.char_indices() {
            match quote {
                Some('"') if escaped => escaped = false,
                Some('"') if c == '\\' => escaped = true,
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == '"' || c == '\'' => quote = Some(c),
                None if c == '#' => {
                    cut = i;
                    break;
                }
                None => {}
            }
        }
        let kept = line[..cut].trim_end();
        if !kept.trim().is_empty() {
            out.push_str(kept);
            out.push('\n');
        }
    }
    out
}
