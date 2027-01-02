//! Daemon IPC client, status polling (with `UNCOIL_PIPE` pipe-status fallback for `uncoild --fake`),
//! redacted engine log reader, and OS engine start/restart control.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::time::{SystemTime, UNIX_EPOCH};
use uncoil_core::config::{Config, Status};
use uncoil_core::ipc::{self, Client, Command};

/// The daemon rewrites `status.json` continuously; older than this means it is not running.
pub const STATUS_STALE_S: u64 = 10;
const MAX_LOG_READ_BYTES: u64 = 512 * 1024;

/// A failed daemon call preserving `uncoil_core::ipc::CodedError` and reachability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DaemonFailure {
    pub message: String,
    pub code: Option<&'static str>,
    pub unreachable: bool,
}

impl DaemonFailure {
    pub fn new(e: anyhow::Error, unreachable: bool) -> Self {
        let code = e.downcast_ref::<ipc::CodedError>().map(|c| c.code);
        Self { message: format!("{e:#}"), code, unreachable }
    }
}

impl std::fmt::Display for DaemonFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Control pipe / Unix socket path: `UNCOIL_PIPE` overrides the default (e.g. `uncoild --fake`).
pub fn pipe_name() -> String {
    std::env::var("UNCOIL_PIPE").unwrap_or_else(|_| ipc::default_pipe_name())
}

/// True when `UNCOIL_PIPE` is explicitly set in the environment.
pub fn has_explicit_pipe_env() -> bool {
    std::env::var_os("UNCOIL_PIPE").is_some_and(|v| !v.is_empty())
}

#[derive(Debug, Clone)]
pub struct DaemonClient {
    pipe: String,
    prefer_pipe_status: bool,
}

impl DaemonClient {
    pub fn from_env() -> Self {
        Self { pipe: pipe_name(), prefer_pipe_status: has_explicit_pipe_env() }
    }

    pub fn with_pipe(pipe: impl Into<String>) -> Self {
        Self { pipe: pipe.into(), prefer_pipe_status: true }
    }

    pub fn pipe(&self) -> &str {
        &self.pipe
    }

    pub fn call_blocking<T: DeserializeOwned>(
        &self,
        device: Option<&str>,
        command: &Command,
    ) -> Result<T, DaemonFailure> {
        let mut client = Client::connect_to(&self.pipe).map_err(|e| DaemonFailure::new(e, true))?;
        let response = client.call(device, command).map_err(|e| DaemonFailure::new(e, true))?;
        response.into_result::<T>().map_err(|e| DaemonFailure::new(e, false))
    }

    pub fn call_raw_blocking(
        &self,
        device: Option<&str>,
        cmd: &str,
        args: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, DaemonFailure> {
        let args = args.map(|a| a.to_string());
        let command = Command::from_parts(cmd, args.as_deref()).map_err(|e| DaemonFailure::new(e, false))?;
        self.call_blocking(device, &command)
    }

    /// Read daemon status. When `UNCOIL_PIPE` (or a custom pipe) is set, polls the pipe directly
    /// first so `uncoild --fake` works without touching real `status.json`.
    pub fn read_status_blocking(&self) -> Option<Status> {
        if self.prefer_pipe_status {
            return self.call_blocking::<Status>(None, &Command::Status).ok();
        }
        if let Some(s) = read_status_file() {
            return Some(s);
        }
        self.call_blocking::<Status>(None, &Command::Status).ok()
    }
}

pub fn read_status_file() -> Option<Status> {
    let text = std::fs::read_to_string(Status::path()).ok()?;
    let status: Status = serde_json::from_str(&text).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (now.saturating_sub(status.updated_unix) <= STATUS_STALE_S).then_some(status)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EngineLog {
    pub exists: bool,
    pub lines: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineAction {
    Start,
    Restart,
}

pub fn validate_engine_action(action: &str) -> Result<EngineAction, String> {
    match action {
        "start" => Ok(EngineAction::Start),
        "restart" => Ok(EngineAction::Restart),
        _ => Err("Invalid engine action. Only \"start\" or \"restart\" is allowed.".into()),
    }
}

fn is_home_boundary_prev(s: &str, byte_idx: usize) -> bool {
    byte_idx == 0 || s[..byte_idx].chars().next_back().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
}

fn is_home_boundary_next(s: &str, byte_idx: usize) -> bool {
    match s[byte_idx..].chars().next() {
        None | Some('/') | Some('\\') => true,
        Some(c) => !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')),
    }
}

fn is_generic_name_stop_for(c: char, open_quote: Option<char>) -> bool {
    c == '/'
        || c == '\\'
        || c.is_whitespace()
        || matches!(c, '"' | ',' | ';' | ')' | ']' | '}')
        || (c == '\'' && open_quote == Some('\''))
}

fn is_extended_name_disallowed_for(c: char, open_quote: Option<char>) -> bool {
    is_generic_name_stop_for(c, open_quote) || matches!(c, '(' | '[' | '{' | ':' | '=' | '<' | '>' | '|')
}

fn is_standard_home_root(cand: &str) -> bool {
    let bytes = cand.as_bytes();
    let rest = if cand.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("/users/")) {
        &cand[7..]
    } else if cand.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("/home/")) {
        &cand[6..]
    } else if bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':')
        && matches!(bytes.get(2), Some(b'\\') | Some(b'/'))
        && cand.get(3..8).is_some_and(|s| s.eq_ignore_ascii_case("users"))
        && matches!(bytes.get(8), Some(b'\\') | Some(b'/'))
    {
        &cand[9..]
    } else {
        return false;
    };
    !rest.is_empty() && !rest.contains(['/', '\\'])
}

fn scan_extended_home_name(
    s: &str,
    name_start: usize,
    from: usize,
    is_windows: bool,
    open_quote: Option<char>,
) -> Option<usize> {
    let mut peek = from;
    let mut last_was_space = false;
    while peek < s.len() && peek - name_start <= 64 {
        let ch = s[peek..].chars().next().expect("valid char boundary");
        if ch == ' ' {
            last_was_space = true;
            peek += 1;
            continue;
        }
        let is_sep = ch == '/' || (is_windows && ch == '\\');
        let is_close_quote = open_quote.is_some_and(|q| ch == q);
        if (is_sep || is_close_quote) && !last_was_space {
            return Some(peek);
        }
        if is_extended_name_disallowed_for(ch, open_quote) {
            break;
        }
        last_was_space = false;
        peek += ch.len_utf8();
    }
    None
}

fn match_repeated_sep(s: &str, idx: usize, allow_backslash: bool) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut end = idx;
    while let Some(&b) = bytes.get(end) {
        if b == b'/' || (allow_backslash && b == b'\\') {
            end += 1;
        } else {
            break;
        }
    }
    (end > idx).then_some(end)
}

pub fn sanitize_log_text_with_homes(input: &str, homes: &[&str]) -> String {
    let mut candidates: Vec<String> = Vec::new();
    for raw in homes {
        let trimmed = raw.trim_end_matches(['/', '\\']);
        if trimmed.len() <= 1 {
            continue;
        }
        // Skip bare Windows drive roots like "C:".
        if trimmed.len() == 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.as_bytes()[1] == b':' {
            continue;
        }
        candidates.push(trimmed.to_string());
        let flipped: String = trimmed
            .chars()
            .map(|c| {
                if c == '\\' {
                    '/'
                } else if c == '/' {
                    '\\'
                } else {
                    c
                }
            })
            .collect();
        if flipped != trimmed {
            candidates.push(flipped);
        }
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.len()));
    candidates.dedup();

    // Pass 1: redact explicit HOME / USERPROFILE prefixes (handles usernames containing spaces).
    let mut stage = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let mut matched = false;
        let prev_ch = if i == 0 { None } else { input[..i].chars().next_back() };
        let open_quote = match prev_ch {
            Some('"') => Some('"'),
            Some('\'') => Some('\''),
            _ => None,
        };
        if is_home_boundary_prev(input, i) {
            for cand in &candidates {
                let end = i + cand.len();
                let is_windows = cand.contains('\\') || cand.as_bytes().get(1) == Some(&b':');
                let continues_spaced_name = is_standard_home_root(cand)
                    && input.as_bytes().get(end) == Some(&b' ')
                    && scan_extended_home_name(input, end, end, is_windows, open_quote).is_some();
                if input.get(i..end).is_some_and(|slice| slice.eq_ignore_ascii_case(cand))
                    && is_home_boundary_next(input, end)
                    && !continues_spaced_name
                {
                    let next_byte = input.as_bytes().get(end).copied();
                    if matches!(next_byte, Some(b'/') | Some(b'\\')) {
                        stage.push_str("~/");
                        i = end + 1;
                    } else {
                        stage.push('~');
                        i = end;
                    }
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid char boundary");
            stage.push(ch);
            i += ch.len_utf8();
        }
    }

    // Pass 2: redact generic macOS, Linux, and Windows user home directories.
    let mut out = String::with_capacity(stage.len());
    let bytes = stage.as_bytes();
    let mut j = 0;
    while j < stage.len() {
        let prev_ch = if j == 0 { None } else { stage[..j].chars().next_back() };
        let prev_ok = prev_ch.is_none_or(|c| !c.is_ascii_alphanumeric());
        let prefix = if prev_ok {
            if bytes.get(j).is_some_and(u8::is_ascii_alphabetic) && bytes.get(j + 1) == Some(&b':') {
                if let Some(after_s1) = match_repeated_sep(&stage, j + 2, true) {
                    if stage.get(after_s1..after_s1 + 5).is_some_and(|s| s.eq_ignore_ascii_case("users")) {
                        match_repeated_sep(&stage, after_s1 + 5, true).map(|end| (end - j, true))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else if let Some(after_s1) = match_repeated_sep(&stage, j, false) {
                if stage.get(after_s1..after_s1 + 5).is_some_and(|s| s.eq_ignore_ascii_case("users")) {
                    match_repeated_sep(&stage, after_s1 + 5, false).map(|end| (end - j, false))
                } else if stage.get(after_s1..after_s1 + 4).is_some_and(|s| s.eq_ignore_ascii_case("home")) {
                    match_repeated_sep(&stage, after_s1 + 4, false).map(|end| (end - j, false))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some((plen, is_windows)) = prefix {
            let open_quote = match prev_ch {
                Some('"') => Some('"'),
                Some('\'') => Some('\''),
                _ => None,
            };
            let name_start = j + plen;
            let mut name_end = name_start;
            while name_end < stage.len() {
                let ch = stage[name_end..].chars().next().expect("valid char boundary");
                if is_generic_name_stop_for(ch, open_quote) {
                    break;
                }
                name_end += ch.len_utf8();
            }
            if name_end > name_start
                && bytes.get(name_end) == Some(&b' ')
                && let Some(ext_end) = scan_extended_home_name(&stage, name_start, name_end, is_windows, open_quote)
            {
                name_end = ext_end;
            }
            if name_end > name_start {
                if let Some(sep_end) = match_repeated_sep(&stage, name_end, is_windows) {
                    out.push_str("~/");
                    j = sep_end;
                } else {
                    out.push('~');
                    j = name_end;
                }
                continue;
            }
        }

        let ch = stage[j..].chars().next().expect("valid char boundary");
        out.push(ch);
        j += ch.len_utf8();
    }
    out
}

pub fn sanitize_log_text(input: &str) -> String {
    let home = std::env::var("HOME").ok();
    let userprofile = std::env::var("USERPROFILE").ok();
    let mut homes: Vec<&str> = Vec::new();
    if let Some(h) = home.as_deref() {
        homes.push(h);
    }
    if let Some(u) = userprofile.as_deref() {
        homes.push(u);
    }
    sanitize_log_text_with_homes(input, &homes)
}

pub fn open_config_dir() -> Result<(), String> {
    let dir = Config::dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not prepare config folder: {}", sanitize_log_text(&e.to_string())))?;
    open::that(&dir).map_err(|e| format!("could not open config folder: {}", sanitize_log_text(&e.to_string())))
}

pub fn read_engine_log(max_lines: Option<usize>) -> Result<EngineLog, String> {
    use std::io::{Read, Seek, SeekFrom};
    let limit = max_lines.unwrap_or(200).clamp(1, 500);
    let path = Config::state_dir().join("uncoild.log");
    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(EngineLog { exists: false, lines: Vec::new(), truncated: false });
        }
        Err(e) => return Err(format!("could not read engine log: {}", sanitize_log_text(&e.to_string()))),
    };
    let len = file
        .metadata()
        .map_err(|e| format!("could not inspect engine log: {}", sanitize_log_text(&e.to_string())))?
        .len();
    let truncated_bytes = len > MAX_LOG_READ_BYTES;
    if truncated_bytes {
        file.seek(SeekFrom::Start(len - MAX_LOG_READ_BYTES))
            .map_err(|e| format!("could not read engine log: {}", sanitize_log_text(&e.to_string())))?;
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|e| format!("could not read engine log: {}", sanitize_log_text(&e.to_string())))?;
    let text = String::from_utf8_lossy(&buf);
    let all_lines: Vec<&str> = if truncated_bytes { text.lines().skip(1).collect() } else { text.lines().collect() };
    let truncated = truncated_bytes || all_lines.len() > limit;
    let start = all_lines.len().saturating_sub(limit);
    let lines = all_lines[start..].iter().map(|line| sanitize_log_text(line)).collect();
    Ok(EngineLog { exists: true, lines, truncated })
}

#[cfg(target_os = "macos")]
pub fn run_engine_control(action: EngineAction) -> Result<(), String> {
    const LAUNCHAGENT_LABEL: &str = "io.github.justinthevoid.uncoil.daemon";
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Could not determine your home folder to locate the LaunchAgent.".to_string())?;
    let plist = home.join("Library").join("LaunchAgents").join(format!("{LAUNCHAGENT_LABEL}.plist"));
    if !plist.is_file() {
        return Err("The uncoil LaunchAgent is not installed. Run scripts/install-launchagent.sh first.".into());
    }
    let id_out = std::process::Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|e| format!("Could not determine user id: {}", sanitize_log_text(&e.to_string())))?;
    if !id_out.status.success() {
        return Err("Could not determine user id for launchctl.".into());
    }
    let uid = String::from_utf8_lossy(&id_out.stdout).trim().to_string();
    if uid.is_empty() || !uid.chars().all(|c| c.is_ascii_digit()) {
        return Err("Could not determine a valid numeric user id for launchctl.".into());
    }
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCHAGENT_LABEL}");
    let loaded = std::process::Command::new("/bin/launchctl")
        .args(["print", &service])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let out = if loaded {
        let args: &[&str] = match action {
            EngineAction::Restart => &["kickstart", "-k", &service],
            EngineAction::Start => &["kickstart", &service],
        };
        std::process::Command::new("/bin/launchctl").args(args).output()
    } else {
        let plist_str = plist.to_string_lossy().into_owned();
        std::process::Command::new("/bin/launchctl").args(["bootstrap", &domain, &plist_str]).output()
    }
    .map_err(|e| format!("Could not run launchctl: {}", sanitize_log_text(&e.to_string())))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let detail = if !stderr.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        let msg = if detail.is_empty() {
            format!("launchctl exited with status {}.", out.status)
        } else {
            format!("launchctl failed: {}", sanitize_log_text(detail))
        };
        return Err(msg);
    }
    Ok(())
}

#[cfg(windows)]
pub fn run_engine_control(action: EngineAction) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let schtasks =
        |args: &[&str]| std::process::Command::new("schtasks.exe").args(args).creation_flags(CREATE_NO_WINDOW).output();
    if action == EngineAction::Restart {
        let _ = schtasks(&["/End", "/TN", "uncoil"]);
    }
    let out = schtasks(&["/Run", "/TN", "uncoil"])
        .map_err(|e| format!("Could not run schtasks.exe: {}", sanitize_log_text(&e.to_string())))?;
    if !out.status.success() {
        let installed = schtasks(&["/Query", "/TN", "uncoil"]).map(|o| o.status.success()).unwrap_or(false);
        if !installed {
            return Err("The uncoil scheduled task is not installed. Run scripts\\install-task.ps1 first.".into());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let detail = if !stderr.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        let msg = if detail.is_empty() {
            format!("schtasks.exe exited with status {}.", out.status)
        } else {
            format!("Could not start scheduled task: {}", sanitize_log_text(detail))
        };
        return Err(msg);
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn run_engine_control(_action: EngineAction) -> Result<(), String> {
    Err("Starting or restarting the engine from the app is only supported on Windows and macOS.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_keep_their_code() {
        let e = DaemonFailure::new(ipc::coded(ipc::codes::LEFT_CLICK_GUARD, "This would leave no button."), false);
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"message":"This would leave no button.","code":"left_click_guard","unreachable":false}"#
        );
        let e = DaemonFailure::new(anyhow::anyhow!("cannot reach uncoild"), true);
        assert_eq!(e, DaemonFailure { message: "cannot reach uncoild".into(), code: None, unreachable: true });
    }

    #[test]
    fn sanitize_log_text_redacts_home_paths() {
        let s = |text: &str, homes: &[&str]| sanitize_log_text_with_homes(text, homes);
        assert_eq!(
            s("loaded /Users/example/Library/Application Support/uncoil/config.json", &[]),
            "loaded ~/Library/Application Support/uncoil/config.json"
        );
        assert_eq!(s("reading /home/alice/.config/uncoil/config.json", &[]), "reading ~/.config/uncoil/config.json");
        assert_eq!(
            s(r"config at C:\Users\Bob\AppData\Roaming\uncoil\config.json", &[]),
            r"config at ~/AppData\Roaming\uncoil\config.json"
        );
        assert_eq!(s(r"path c:\users\bob\file.txt", &[]), "path ~/file.txt");
        assert_eq!(s("alt D:/Users/Carol/uncoil/config.json", &[]), "alt ~/uncoil/config.json");
        assert_eq!(
            s("spaced /Users/Jane Doe/Library/Application Support/uncoil", &["/Users/Jane Doe"]),
            "spaced ~/Library/Application Support/uncoil"
        );
        assert_eq!(
            s(r"win C:\Users\Jane Doe\AppData\Local\uncoil\uncoild.log", &[r"C:\Users\Jane Doe\"]),
            r"win ~/AppData\Local\uncoil\uncoild.log"
        );
        assert_eq!(s("prefix /Users/alice/foo", &["/Users/al"]), "prefix ~/foo");
        assert_eq!(s("plain /Users/alice", &["/Users/alice"]), "plain ~");
        assert_eq!(s("quoted \"/home/dev\"", &[]), "quoted \"~\"");
        assert_eq!(
            s("/Users/Jane Doe/Library/Application Support/uncoil/config.json", &[]),
            "~/Library/Application Support/uncoil/config.json"
        );
        assert_eq!(s(r"C:\\Users\\Bob\\AppData\\file.txt", &[]), r"~/AppData\\file.txt");
        assert_eq!(s(r"C:\\Users\\Jane Doe\\AppData\\file.txt", &[]), r"~/AppData\\file.txt");
        assert_eq!(s("quoted \"/Users/Jane Doe\"", &[]), "quoted \"~\"");
        assert_eq!(s("see /Users/alice and /tmp/foo", &[]), "see ~ and /tmp/foo");
        assert_eq!(s("loaded /Users/alice (read/write)", &[]), "loaded ~ (read/write)");
        assert_eq!(s("/Users/Jane Doe/Library/x", &["/Users/Jane"]), "~/Library/x");
        assert_eq!(s("loaded /Volumes/Data/jane with a/b", &["/Volumes/Data/jane"]), "loaded ~ with a/b");
        assert_eq!(s("/home/corp/jane is read/write", &["/home/corp/jane"]), "~ is read/write");
        assert_eq!(s("err /home/ömer/config.json", &["/home/ömer"]), "err ~/config.json");
        assert_eq!(s("err /mnt/é/u/config.json", &["/mnt/é/u"]), "err ~/config.json");
        assert_eq!(s("/Users/Sean O'Brien/Library/x", &[]), "~/Library/x");
        assert_eq!(s("'/home/dev'", &[]), "'~'");
        assert_eq!(s("/Users/Jane  Doe/Library/x", &[]), "~/Library/x");
        assert_eq!(s("café — opened Razer Test (00AA, wired) ✓", &[]), "café — opened Razer Test (00AA, wired) ✓");
    }

    #[test]
    fn validate_engine_action_accepts_only_start_and_restart() {
        assert_eq!(validate_engine_action("start"), Ok(EngineAction::Start));
        assert_eq!(validate_engine_action("restart"), Ok(EngineAction::Restart));
        for bad in ["", "stop", "kill", "Start", "restart && echo hi", "bootstrap"] {
            assert!(validate_engine_action(bad).is_err(), "expected {bad:?} to be rejected");
        }
    }
}
