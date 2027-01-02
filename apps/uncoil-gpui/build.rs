use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect_json_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut entries = Vec::new();
    let read_dir = fs::read_dir(dir).unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()));
    for entry in read_dir {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let id = path.file_stem().and_then(|s| s.to_str()).expect("utf8 stem").to_string();
            entries.push((id, path));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn rust_str(s: &str) -> String {
    format!("{s:?}")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let art_dir = manifest_dir.join("../uncoil/src/lib/art");
    let kb_dir = art_dir.join("keyboards");
    let mice_dir = art_dir.join("mice");
    let basilisk_ts = art_dir.join("basilisk.ts");

    println!("cargo:rerun-if-changed={}", kb_dir.display());
    println!("cargo:rerun-if-changed={}", mice_dir.display());
    println!("cargo:rerun-if-changed={}", basilisk_ts.display());

    let kb_files = collect_json_files(&kb_dir);
    let mouse_files = collect_json_files(&mice_dir);

    let mut out = String::new();
    out.push_str("pub const KEYBOARD_ART_FILES: &[(&str, &str)] = &[\n");
    for (id, path) in &kb_files {
        let abs = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        println!("cargo:rerun-if-changed={}", abs.display());
        out.push_str(&format!("    ({}, include_str!({})),\n", rust_str(id), rust_str(&abs.to_string_lossy())));
    }
    out.push_str("];\n\n");

    out.push_str("pub const MOUSE_ART_FILES: &[(&str, &str)] = &[\n");
    for (id, path) in &mouse_files {
        let abs = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        println!("cargo:rerun-if-changed={}", abs.display());
        out.push_str(&format!("    ({}, include_str!({})),\n", rust_str(id), rust_str(&abs.to_string_lossy())));
    }
    out.push_str("];\n\n");

    let basilisk_abs = fs::canonicalize(&basilisk_ts).unwrap_or_else(|_| basilisk_ts.clone());
    println!("cargo:rerun-if-changed={}", basilisk_abs.display());
    out.push_str(&format!(
        "pub const BASILISK_TS: &str = include_str!({});\n",
        rust_str(&basilisk_abs.to_string_lossy())
    ));

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("art_assets.rs"), out).expect("write art_assets.rs");

    #[cfg(windows)]
    {
        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let rc_file = manifest_dir.join("resources").join("windows").join("uncoil.rc");
            let icon_dir = manifest_dir.join("..").join("uncoil").join("src-tauri").join("icons");
            println!("cargo:rerun-if-changed={}", rc_file.display());
            println!("cargo:rerun-if-changed={}", icon_dir.join("icon.ico").display());
            embed_resource::compile(&rc_file, embed_resource::ParamsIncludeDirs([icon_dir.as_os_str()]))
                .manifest_required()
                .unwrap();
        }
    }
}
