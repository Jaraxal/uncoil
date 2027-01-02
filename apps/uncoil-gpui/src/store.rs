//! Shared configuration store: atomic `config.json` persistence, external-edit conflict
//! detection (`ConfigSeen`), 50-step lighting undo/redo with 500 ms coalescing, and synchronous
//! close/quit flush.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uncoil_core::config::Config;
use uncoil_core::effect::Effect;
use uncoil_core::layout::Placement;

pub const MAX_HISTORY: usize = 50;
pub const COALESCE_WINDOW: Duration = Duration::from_millis(500);
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq)]
pub struct LightingSnapshot {
    pub effect: Effect,
    pub brightness: f32,
    pub saturation: f32,
    pub desk: HashMap<String, Placement>,
}

impl LightingSnapshot {
    pub fn from_config(config: &Config) -> Self {
        Self {
            effect: config.effect.clone(),
            brightness: config.brightness,
            saturation: config.saturation,
            desk: config.desk.clone(),
        }
    }

    pub fn apply_to(&self, config: &mut Config) {
        config.effect = self.effect.clone();
        config.brightness = self.brightness;
        config.saturation = self.saturation;
        config.desk = self.desk.clone();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    Conflict(String),
    Invalid(String),
    Io(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Conflict(m) | SaveError::Invalid(m) | SaveError::Io(m) => f.write_str(m),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
    pub config: Config,
    /// File text as last loaded or saved (`None` until first load; `Some(None)` when file absent).
    seen_text: Option<Option<String>>,
    pub dirty: bool,
    pub load_error: Option<String>,
    pub save_error: Option<String>,
    pub conflict: bool,
    undo_stack: Vec<LightingSnapshot>,
    redo_stack: Vec<LightingSnapshot>,
    last_coalesce: Option<(String, Instant)>,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            config: Config::default(),
            seen_text: None,
            dirty: false,
            load_error: None,
            save_error: None,
            conflict: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_coalesce: None,
        }
    }

    pub fn default_path() -> Self {
        Self::new(Config::path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_disk_text(&self) -> Option<String> {
        std::fs::read_to_string(&self.path).ok()
    }

    pub fn load(&mut self) -> Result<(), String> {
        let text = self.read_disk_text();
        let config = match &text {
            None => Config::default(),
            Some(raw) => match serde_json::from_str::<Config>(raw) {
                Ok(c) => c,
                Err(e) => {
                    let msg = format!(
                        "{} is not valid ({e}). Fix the file (or delete it to start over), then reload.",
                        self.path.display()
                    );
                    self.load_error = Some(msg.clone());
                    return Err(msg);
                }
            },
        };
        self.config = config;
        self.seen_text = Some(text);
        self.dirty = false;
        self.load_error = None;
        self.save_error = None;
        self.conflict = false;
        Ok(())
    }

    pub fn reload_from_disk(&mut self) -> Result<(), String> {
        self.load()?;
        self.clear_history();
        Ok(())
    }

    /// Reload from disk only when there are no unsaved edits or active conflict.
    /// Otherwise preserve in-memory edits, flag `conflict = true`, and set `save_error`.
    pub fn reload_if_clean_or_flag_conflict(&mut self) -> bool {
        if self.dirty || self.conflict {
            self.conflict = true;
            self.save_error =
                Some("config.json was changed outside the app. Keep your changes or reload the file.".into());
            false
        } else {
            let _ = self.reload_from_disk();
            true
        }
    }

    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_coalesce = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Snapshot lighting fields BEFORE mutating them. Rapid edits with the same `coalesce_key`
    /// within 500 ms collapse into one undo step.
    pub fn record_change(&mut self, coalesce_key: Option<&str>, now: Instant) {
        let before = LightingSnapshot::from_config(&self.config);
        self.redo_stack.clear();
        self.dirty = true;

        if let Some(key) = coalesce_key
            && let Some((last_key, last_at)) = &self.last_coalesce
            && last_key == key
            && now.duration_since(*last_at) <= COALESCE_WINDOW
        {
            self.last_coalesce = Some((key.to_string(), now));
            return;
        }

        if self.undo_stack.last().is_some_and(|top| top == &before) {
            self.last_coalesce = coalesce_key.map(|k| (k.to_string(), now));
            return;
        }

        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.last_coalesce = coalesce_key.map(|k| (k.to_string(), now));
    }

    pub fn undo(&mut self) -> bool {
        let current = LightingSnapshot::from_config(&self.config);
        while let Some(target) = self.undo_stack.pop() {
            if target == current {
                continue;
            }
            self.redo_stack.push(current);
            if self.redo_stack.len() > MAX_HISTORY {
                self.redo_stack.remove(0);
            }
            self.last_coalesce = None;
            target.apply_to(&mut self.config);
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        let current = LightingSnapshot::from_config(&self.config);
        while let Some(target) = self.redo_stack.pop() {
            if target == current {
                continue;
            }
            self.undo_stack.push(current);
            if self.undo_stack.len() > MAX_HISTORY {
                self.undo_stack.remove(0);
            }
            self.last_coalesce = None;
            target.apply_to(&mut self.config);
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn has_external_change(&self) -> bool {
        self.seen_text.as_ref().is_some_and(|seen| *seen != self.read_disk_text())
    }

    /// Atomically persist `self.config`. When `force` is false, refuses to overwrite external edits
    /// and sets `self.conflict = true`. Returns `Ok(true)` if the file was written.
    pub fn save_now(&mut self, force: bool) -> Result<bool, SaveError> {
        if self.load_error.is_some() && !force {
            let msg = self.load_error.clone().unwrap_or_else(|| "config.json could not be loaded".into());
            return Err(SaveError::Invalid(msg));
        }
        if !force && self.seen_text.as_ref().is_some_and(|seen| *seen != self.read_disk_text()) {
            let msg = "config.json was changed outside the app. Keep your changes or reload the file.".to_string();
            self.conflict = true;
            self.save_error = Some(msg.clone());
            return Err(SaveError::Conflict(msg));
        }
        validate_config_finite(&self.config).map_err(|e| {
            let msg = format!("invalid config: {e}");
            self.save_error = Some(msg.clone());
            SaveError::Invalid(msg)
        })?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                let msg = format!("could not create {}: {e}", dir.display());
                self.save_error = Some(msg.clone());
                SaveError::Io(msg)
            })?;
        }
        let serialized = serde_json::to_string_pretty(&self.config).expect("config serialises");
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, &serialized).map_err(|e| {
            let msg = format!("could not save {}: {e}", self.path.display());
            self.save_error = Some(msg.clone());
            SaveError::Io(msg)
        })?;
        std::fs::rename(&tmp, &self.path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            let msg = format!("could not save {}: {e}", self.path.display());
            self.save_error = Some(msg.clone());
            SaveError::Io(msg)
        })?;
        self.seen_text = Some(Some(serialized));
        self.dirty = false;
        self.load_error = None;
        self.save_error = None;
        self.conflict = false;
        Ok(true)
    }

    /// Synchronous close/quit flush. Succeeds immediately when nothing is dirty and no conflict is open.
    pub fn flush_now(&mut self) -> Result<(), SaveError> {
        if !self.dirty && !self.conflict {
            return Ok(());
        }
        self.save_now(false).map(|_| ())
    }

    pub fn keep_mine(&mut self) -> Result<(), SaveError> {
        self.save_now(true).map(|_| ())
    }
}

fn validate_effect_finite(effect: &Effect) -> Result<(), String> {
    let finite = |v: f32, name: &str| if v.is_finite() { Ok(()) } else { Err(format!("{name} must be finite")) };
    match effect {
        Effect::Wave { angle_deg, period_s, wavelength, .. } => {
            finite(*angle_deg, "angle_deg")?;
            finite(*period_s, "period_s")?;
            finite(*wavelength, "wavelength")
        }
        Effect::Spectrum { period_s } | Effect::Breathing { period_s, .. } => finite(*period_s, "period_s"),
        Effect::Starlight { density, twinkle_s, .. } => {
            finite(*density, "density")?;
            finite(*twinkle_s, "twinkle_s")
        }
        Effect::Fire { speed, height } => {
            finite(*speed, "speed")?;
            finite(*height, "height")
        }
        Effect::Wheel { period_s, center, .. } => {
            finite(*period_s, "period_s")?;
            if let Some([x, y]) = center {
                finite(*x, "center.x")?;
                finite(*y, "center.y")?;
            }
            Ok(())
        }
        Effect::Reactive { fade_s, .. } => finite(*fade_s, "fade_s"),
        Effect::Ripple { speed, width, fade_s, .. } => {
            finite(*speed, "speed")?;
            finite(*width, "width")?;
            finite(*fade_s, "fade_s")
        }
        Effect::AudioMeter { sensitivity, .. } => finite(*sensitivity, "sensitivity"),
        Effect::Studio { layers } => {
            for l in layers {
                finite(l.opacity, "layer.opacity")?;
                validate_effect_finite(&l.effect)?;
            }
            Ok(())
        }
        Effect::Static { .. } | Effect::Off => Ok(()),
    }
}

fn validate_config_finite(config: &Config) -> Result<(), String> {
    if !config.brightness.is_finite() {
        return Err("brightness must be finite".into());
    }
    if !config.saturation.is_finite() {
        return Err("saturation must be finite".into());
    }
    for (id, p) in &config.desk {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(format!("desk placement for {id} must be finite"));
        }
    }
    validate_effect_finite(&config.effect)?;
    for look in &config.looks {
        if !look.brightness.is_finite() || !look.saturation.is_finite() {
            return Err(format!("look {:?} has non-finite values", look.name));
        }
        validate_effect_finite(&look.effect)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uncoil_core::color::Rgb;

    #[test]
    fn undo_redo_coalesces_within_window_and_caps_at_50() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ConfigStore::new(dir.path().join("config.json"));
        store.load().unwrap();

        let t0 = Instant::now();
        store.record_change(Some("brightness"), t0);
        store.config.brightness = 0.8;
        store.record_change(Some("brightness"), t0 + Duration::from_millis(200));
        store.config.brightness = 0.5;
        assert_eq!(store.undo_stack.len(), 1, "rapid edits with same key coalesce");

        store.record_change(Some("brightness"), t0 + Duration::from_millis(800));
        store.config.brightness = 0.2;
        assert_eq!(store.undo_stack.len(), 2);

        assert!(store.undo());
        assert!((store.config.brightness - 0.5).abs() < 1e-6);
        assert!(store.undo());
        assert!((store.config.brightness - 1.0).abs() < 1e-6);
        assert!(store.redo());
        assert!((store.config.brightness - 0.5).abs() < 1e-6);

        // Unrelated fields are preserved across undo/redo.
        store.config.fps = 60;
        store.record_change(None, t0 + Duration::from_secs(2));
        store.config.effect = Effect::Off;
        assert!(store.undo());
        assert_eq!(store.config.fps, 60);
        assert_ne!(store.config.effect, Effect::Off);

        for i in 0..70u8 {
            store.record_change(None, t0 + Duration::from_secs(10 + u64::from(i)));
            store.config.effect = Effect::Static { color: Rgb(i, 0, 0) };
        }
        assert_eq!(store.undo_stack.len(), MAX_HISTORY);
    }

    #[test]
    fn external_edit_triggers_conflict_and_blocks_flush() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut store = ConfigStore::new(path.clone());
        store.load().unwrap();
        store.save_now(false).unwrap();

        // User edits in app.
        store.record_change(None, Instant::now());
        store.config.brightness = 0.4;

        // External CLI/editor updates the file on disk.
        let external = Config { brightness: 0.75, ..Config::default() };
        std::fs::write(&path, serde_json::to_string_pretty(&external).unwrap()).unwrap();

        let err = store.flush_now().unwrap_err();
        assert!(matches!(err, SaveError::Conflict(_)));
        assert!(store.conflict);
        assert!(store.dirty);
        // External file must remain untouched.
        let disk: Config = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!((disk.brightness - 0.75).abs() < 1e-6);

        // Reload accepts disk copy and clears conflict.
        let mut reloaded = store.clone();
        reloaded.reload_from_disk().unwrap();
        assert!(!reloaded.conflict && !reloaded.dirty);
        assert!((reloaded.config.brightness - 0.75).abs() < 1e-6);

        // Keep mine forces the write.
        store.keep_mine().unwrap();
        assert!(!store.conflict && !store.dirty);
        let disk_after: Config = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!((disk_after.brightness - 0.4).abs() < 1e-6);
    }

    #[test]
    fn corrupt_config_is_not_silently_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{broken json").unwrap();
        let mut store = ConfigStore::new(path.clone());
        assert!(store.load().is_err());
        assert!(store.load_error.is_some());
        assert!(matches!(store.save_now(false), Err(SaveError::Invalid(_))));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{broken json");
    }

    #[test]
    fn non_finite_values_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ConfigStore::new(dir.path().join("config.json"));
        store.load().unwrap();
        store.config.brightness = f32::NAN;
        store.dirty = true;
        assert!(matches!(store.flush_now(), Err(SaveError::Invalid(_))));
    }

    #[test]
    fn reload_if_clean_or_flag_conflict_preserves_dirty_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut store = ConfigStore::new(path.clone());
        store.load().unwrap();
        store.save_now(false).unwrap();

        // Clean store reloads updated disk state.
        let ext1 = Config { brightness: 0.65, ..Config::default() };
        std::fs::write(&path, serde_json::to_string_pretty(&ext1).unwrap()).unwrap();
        assert!(store.reload_if_clean_or_flag_conflict());
        assert!(!store.conflict && !store.dirty);
        assert!((store.config.brightness - 0.65).abs() < 1e-6);

        // Dirty store keeps in-memory edits and flags conflict instead of overwriting.
        store.record_change(None, Instant::now());
        store.config.brightness = 0.25;
        let ext2 = Config { brightness: 0.90, ..Config::default() };
        std::fs::write(&path, serde_json::to_string_pretty(&ext2).unwrap()).unwrap();
        assert!(!store.reload_if_clean_or_flag_conflict());
        assert!(store.conflict);
        assert!(store.dirty);
        assert!(store.save_error.is_some());
        assert!((store.config.brightness - 0.25).abs() < 1e-6);
    }
}
