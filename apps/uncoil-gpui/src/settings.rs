//! The app's own preferences (`app.json`, shared with the Tauri shell). The daemon never reads it.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uncoil_core::config::Config;

/// Lowest and highest battery warning level the app offers; the second warning is fixed at 10%.
pub const THRESHOLD_RANGE: (u8, u8) = (15, 50);

/// CLI flag passed to start-at-login entries so the app launches hidden in the tray.
pub const TRAY_ARG: &str = "--tray";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn label(self) -> &'static str {
        match self {
            Theme::System => "System",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Closing the window hides it to the tray/menu bar instead of quitting.
    pub close_to_tray: bool,
    /// Start hidden in the tray/menu bar when the user logs in.
    pub start_in_tray: bool,
    /// Notify when a wireless device's battery runs low or finishes charging.
    pub battery_notifications: bool,
    /// Percent for the first low battery notification.
    pub battery_threshold: u8,
    /// Window appearance override (`system`, `light`, or `dark`).
    pub theme: Theme,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_to_tray: false,
            start_in_tray: false,
            battery_notifications: true,
            battery_threshold: 20,
            theme: Theme::System,
        }
    }
}

impl AppSettings {
    pub fn path() -> PathBuf {
        Config::dir().join("app.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<AppSettings>(&t).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).expect("settings serialise"))?;
        std::fs::rename(tmp, path)
    }

    pub fn sanitized(mut self) -> Self {
        self.battery_threshold = self.battery_threshold.clamp(THRESHOLD_RANGE.0, THRESHOLD_RANGE.1);
        self
    }

    /// Closing the window hides it: asked for directly, or implied by starting in the tray.
    pub fn hide_on_close(&self) -> bool {
        self.close_to_tray || self.start_in_tray
    }
}

/// Synchronize the OS start-at-login entry so `app.json` never claims a login entry that doesn't exist.
pub fn sync_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not locate current executable: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder.set_app_name("uncoil");
    builder.set_app_path(&exe_str);
    builder.set_args(&[TRAY_ARG]);
    #[cfg(target_os = "macos")]
    builder.set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
    let autolaunch = builder.build().map_err(|e| format!("could not configure start-at-login: {e}"))?;
    if autolaunch.is_enabled().ok() != Some(enabled) {
        let res = if enabled { autolaunch.enable() } else { autolaunch.disable() };
        res.map_err(|e| format!("could not change the start-at-login entry: {e}"))?;
    }
    Ok(())
}

/// Save `AppSettings`, updating the OS start-at-login entry first when `start_in_tray` changes.
pub fn save_with_autostart(next: AppSettings, prev: &AppSettings) -> Result<AppSettings, String> {
    let next = next.sanitized();
    if next.start_in_tray != prev.start_in_tray {
        sync_autostart(next.start_in_tray)?;
    }
    next.save().map_err(|e| format!("could not save {}: {e}", AppSettings::path().display()))?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_missing_fields() {
        let d = AppSettings::default();
        assert!(
            !d.close_to_tray
                && !d.start_in_tray
                && d.battery_notifications
                && d.battery_threshold == 20
                && d.theme == Theme::System
        );
        let partial: AppSettings = serde_json::from_str(r#"{"close_to_tray": true}"#).unwrap();
        assert_eq!(partial, AppSettings { close_to_tray: true, ..AppSettings::default() });
        assert!(partial.hide_on_close());
    }

    #[test]
    fn threshold_is_kept_in_range() {
        let low = AppSettings { battery_threshold: 3, ..AppSettings::default() }.sanitized();
        assert_eq!(low.battery_threshold, 15);
        let high = AppSettings { battery_threshold: 90, ..AppSettings::default() }.sanitized();
        assert_eq!(high.battery_threshold, 50);
    }

    #[test]
    fn saves_and_loads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.json");
        assert_eq!(AppSettings::load_from(&path), AppSettings::default(), "no file: defaults");
        let s =
            AppSettings { start_in_tray: true, battery_threshold: 30, theme: Theme::Dark, ..AppSettings::default() };
        s.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path), s);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(AppSettings::load_from(&path), AppSettings::default(), "broken file: defaults");
    }
}
