//! Compile-time build metadata (`<short-sha>, <YYYY-MM-DD>` UTC) shared by `uncoild`, `uncoil`, and the app.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const COMMIT: &str = env!("UNCOIL_BUILD_COMMIT");
pub const BUILD_DATE: &str = env!("UNCOIL_BUILD_DATE");

/// Combine a commit hash and UTC build date into `"<sha>, <date>"`, or whichever is present.
pub fn format_build(commit: &str, date: &str) -> String {
    match (commit.trim(), date.trim()) {
        ("", "") => String::new(),
        (c, "") => c.to_string(),
        ("", d) => d.to_string(),
        (c, d) => format!("{c}, {d}"),
    }
}

pub fn build_id() -> String {
    format_build(COMMIT, BUILD_DATE)
}

pub fn build_option() -> Option<String> {
    let b = build_id();
    (!b.is_empty()).then_some(b)
}

/// Format `"<version> (<build>)"` when build metadata is present, else `"<version>"`.
pub fn version_with_build(version: &str, build: Option<&str>) -> String {
    match build.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => format!("{version} ({b})"),
        None => version.to_string(),
    }
}

pub fn full_version() -> String {
    version_with_build(VERSION, build_option().as_deref())
}

/// Compare two `(version, build)` pairs, treating `None` and empty/whitespace strings as equivalent.
pub fn matches(a_version: &str, a_build: Option<&str>, b_version: &str, b_build: Option<&str>) -> bool {
    fn norm(b: Option<&str>) -> Option<&str> {
        b.map(str::trim).filter(|s| !s.is_empty())
    }
    a_version == b_version && norm(a_build) == norm(b_build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_compares_build_versions() {
        assert_eq!(format_build("42e1a4a", "2026-12-31"), "42e1a4a, 2026-12-31");
        assert_eq!(format_build("42e1a4a", ""), "42e1a4a");
        assert_eq!(format_build("", "2026-12-31"), "2026-12-31");
        assert_eq!(format_build("", ""), "");

        assert_eq!(version_with_build("0.1.0", Some("42e1a4a, 2026-12-31")), "0.1.0 (42e1a4a, 2026-12-31)");
        assert_eq!(version_with_build("0.1.0", Some("  ")), "0.1.0");
        assert_eq!(version_with_build("0.1.0", None), "0.1.0");

        assert!(matches("0.1.0", Some("abc, 2026-12-31"), "0.1.0", Some("abc, 2026-12-31")));
        assert!(matches("0.1.0", None, "0.1.0", Some("")));
        assert!(!matches("0.1.0", Some("abc, 2026-12-31"), "0.1.0", Some("def, 2026-12-31")));
        assert!(!matches("0.1.0", Some("abc, 2026-12-30"), "0.1.0", Some("abc, 2026-12-31")));
        assert!(!matches("0.1.0", None, "0.1.0", Some("abc, 2026-12-31")));
        assert!(!matches("0.1.0", Some("abc, 2026-12-31"), "0.2.0", Some("abc, 2026-12-31")));
    }

    #[test]
    fn embedded_build_date_and_commit_are_well_formed() {
        let b = BUILD_DATE.as_bytes();
        assert_eq!(b.len(), 10, "BUILD_DATE={BUILD_DATE:?}");
        assert_eq!(b[4], b'-');
        assert_eq!(b[7], b'-');
        assert!(b.iter().enumerate().all(|(i, &c)| i == 4 || i == 7 || c.is_ascii_digit()), "{BUILD_DATE}");
        assert!(!COMMIT.is_empty(), "expected git commit inside checkout");
        assert!(COMMIT.bytes().all(|c| c.is_ascii_hexdigit()), "{COMMIT}");
    }
}
