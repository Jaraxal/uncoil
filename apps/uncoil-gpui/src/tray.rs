//! System tray / menu bar icon using `tray-icon 0.29` (re-exporting `muda` under `tray_icon::menu`),
//! bridged onto GPUI's foreground executor via `async-channel` so AppKit / Win32 callbacks never deadlock.

use std::collections::HashMap;
use std::sync::Mutex;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use uncoil_core::color::Rgb;
use uncoil_core::config::Config;
use uncoil_core::effect::{Effect, MeterBackground, MeterOrigin, MeterPalette};

use crate::battery::{BatteryReading, short_name};

pub const OPEN_ID: &str = "open";
pub const QUIT_ID: &str = "quit";
pub const LOOK_PREFIX: &str = "look:";
pub const EFFECT_PREFIX: &str = "effect:";
pub const BRIGHTNESS_100: &str = "brightness:100";
pub const BRIGHTNESS_50: &str = "brightness:50";
pub const BRIGHTNESS_25: &str = "brightness:25";
pub const BRIGHTNESS_0: &str = "brightness:0";
pub const BRIGHTNESS_RESTORE: &str = "brightness:restore";

pub const EFFECTS: &[(&str, &str)] = &[
    ("wave", "Wave"),
    ("spectrum", "Spectrum"),
    ("breathing", "Breathing"),
    ("static", "Static"),
    ("starlight", "Starlight"),
    ("fire", "Fire"),
    ("wheel", "Wheel"),
    ("reactive", "Reactive"),
    ("ripple", "Ripple"),
    ("audio_meter", "Audio meter"),
    ("off", "Off"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySignature {
    pub current_effect: String,
    pub studio_item: bool,
    pub brightness_pct: u8,
    pub restore_pct: Option<u8>,
    pub looks: Vec<(String, bool)>,
    pub engine_running: bool,
    pub batteries: Vec<(String, String)>,
}

#[derive(Default)]
pub struct TrayState {
    remembered: Mutex<HashMap<String, Effect>>,
    prev_brightness: Mutex<Option<f32>>,
    shown: Mutex<Option<TraySignature>>,
}

impl TrayState {
    pub fn remember(&self, effect: &Effect) {
        if let (Some(kind), Ok(mut r)) = (kind_of(effect), self.remembered.lock()) {
            r.insert(kind, effect.clone());
        }
    }

    pub fn remembered_effect(&self, kind: &str) -> Option<Effect> {
        self.remembered.lock().ok()?.get(kind).cloned()
    }

    pub fn remember_brightness(&self, brightness: f32) {
        if brightness.is_finite()
            && brightness > 0.005
            && let Ok(mut prev) = self.prev_brightness.lock()
        {
            *prev = Some(brightness.clamp(0.0, 1.0));
        }
    }

    pub fn restore_target(&self) -> f32 {
        self.prev_brightness.lock().ok().and_then(|p| *p).filter(|b| b.is_finite() && *b > 0.005).unwrap_or(1.0)
    }

    pub fn snapshot(&self, config: &Config, engine_running: bool, batteries: &[BatteryReading]) -> TraySignature {
        snapshot_signature(config, self, engine_running, batteries)
    }

    pub fn needs_refresh(&self, sig: &TraySignature) -> bool {
        self.shown.lock().is_ok_and(|shown| shown.as_ref() != Some(sig))
    }

    pub fn set_shown(&self, sig: TraySignature) {
        if let Ok(mut shown) = self.shown.lock() {
            *shown = Some(sig);
        }
    }

    pub fn engine_differs(&self, running: bool) -> bool {
        self.shown.lock().is_ok_and(|shown| shown.as_ref().is_some_and(|s| s.engine_running != running))
    }
}

pub fn kind_of(effect: &Effect) -> Option<String> {
    serde_json::to_value(effect).ok()?.get("kind")?.as_str().map(String::from)
}

pub fn default_effect(kind: &str) -> Option<Effect> {
    match kind {
        "wave" => Some(Effect::Wave { angle_deg: 35.0, period_s: 14.0, wavelength: 26.0, reverse: false }),
        "spectrum" => Some(Effect::Spectrum { period_s: 14.0 }),
        "breathing" => Some(Effect::Breathing { colors: vec![Rgb(224, 163, 62)], period_s: 6.0 }),
        "static" => Some(Effect::Static { color: Rgb(224, 163, 62) }),
        "starlight" => Some(Effect::Starlight { colors: Vec::new(), density: 0.15, twinkle_s: 1.6 }),
        "fire" => Some(Effect::Fire { speed: 1.0, height: 0.6 }),
        "wheel" => Some(Effect::Wheel { period_s: 6.0, reverse: false, center: None }),
        "reactive" => Some(Effect::Reactive { color: None, fade_s: 1.0 }),
        "ripple" => Some(Effect::Ripple { color: None, speed: 14.0, width: 2.0, fade_s: 1.5 }),
        "audio_meter" => Some(Effect::AudioMeter {
            sensitivity: 1.0,
            origin: MeterOrigin::Left,
            palette: MeterPalette::Meter,
            color: None,
            background: MeterBackground::Transparent,
            background_color: None,
        }),
        "off" => Some(Effect::Off),
        _ => None,
    }
}

pub fn format_battery_row(reading: &BatteryReading) -> Option<(String, String)> {
    let pct = reading.battery_pct?;
    let name = short_name(&reading.name);
    let label =
        if reading.charging == Some(true) { format!("{name}: {pct}% (charging)") } else { format!("{name}: {pct}%") };
    Some((reading.id.clone(), label))
}

pub fn brightness_pct(brightness: f32) -> u8 {
    (brightness.clamp(0.0, 1.0) * 100.0).round() as u8
}

pub fn snapshot_signature(
    config: &Config,
    state: &TrayState,
    engine_running: bool,
    batteries: &[BatteryReading],
) -> TraySignature {
    let current_effect = kind_of(&config.effect).unwrap_or_default();
    let studio_item = current_effect == "studio" || state.remembered.lock().is_ok_and(|r| r.contains_key("studio"));
    let pct = brightness_pct(config.brightness);
    let restore_pct = if pct == 0 { Some(brightness_pct(state.restore_target()).max(1)) } else { None };
    let looks = config.looks.iter().map(|l| (l.name.clone(), config.shows(l))).collect();
    let batteries = batteries.iter().filter_map(format_battery_row).collect();
    TraySignature { current_effect, studio_item, brightness_pct: pct, restore_pct, looks, engine_running, batteries }
}

pub fn build_menu(sig: &TraySignature) -> tray_icon::menu::Result<Menu> {
    let menu = Menu::new();

    if !sig.looks.is_empty() {
        for (name, active) in &sig.looks {
            let escaped = name.replace('&', "&&");
            let item = CheckMenuItem::with_id(format!("{LOOK_PREFIX}{name}"), escaped, true, *active, None);
            menu.append(&item)?;
        }
        menu.append(&PredefinedMenuItem::separator())?;
    }

    let effects_sub = Submenu::with_id("submenu:effects", "Effects", true);
    let mut list: Vec<(&str, &str)> = EFFECTS.to_vec();
    if sig.studio_item {
        list.push(("studio", "Studio"));
    }
    for (kind, label) in list {
        let item =
            CheckMenuItem::with_id(format!("{EFFECT_PREFIX}{kind}"), label, true, kind == sig.current_effect, None);
        effects_sub.append(&item)?;
    }
    menu.append(&effects_sub)?;

    let brightness_sub = Submenu::with_id("submenu:brightness", "Brightness", true);
    for (id, label, pct) in [
        (BRIGHTNESS_100, "100%", 100u8),
        (BRIGHTNESS_50, "50%", 50u8),
        (BRIGHTNESS_25, "25%", 25u8),
        (BRIGHTNESS_0, "Off (0%)", 0u8),
    ] {
        let item = CheckMenuItem::with_id(id, label, true, sig.brightness_pct == pct, None);
        brightness_sub.append(&item)?;
    }
    if let Some(restore_pct) = sig.restore_pct {
        brightness_sub.append(&PredefinedMenuItem::separator())?;
        brightness_sub.append(&MenuItem::with_id(
            BRIGHTNESS_RESTORE,
            format!("Restore brightness ({restore_pct}%)"),
            true,
            None,
        ))?;
    }
    menu.append(&brightness_sub)?;

    menu.append(&PredefinedMenuItem::separator())?;
    let engine_label = if sig.engine_running { "Engine: Running" } else { "Engine: Not running" };
    menu.append(&MenuItem::with_id("info:engine", engine_label, false, None))?;
    for (id, label) in &sig.batteries {
        menu.append(&MenuItem::with_id(format!("info:battery:{id}"), label.replace('&', "&&"), false, None))?;
    }

    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&MenuItem::with_id(OPEN_ID, "Open uncoil", true, None))?;
    menu.append(&MenuItem::with_id(QUIT_ID, "Quit app (lighting keeps running)", true, None))?;
    Ok(menu)
}

pub const TEMPLATE_ICON_SIZE: u32 = 32;

struct Arc270 {
    cx: f32,
    cy: f32,
    r: f32,
    ex_x: f32,
    ex_y: f32,
    p1: (f32, f32),
    p2: (f32, f32),
}

fn arc_distance(px: f32, py: f32, arc: &Arc270) -> f32 {
    let dx = px - arc.cx;
    let dy = py - arc.cy;
    if dx * arc.ex_x > 0.0 && dy * arc.ex_y > 0.0 {
        (px - arc.p1.0).hypot(py - arc.p1.1).min((px - arc.p2.0).hypot(py - arc.p2.1))
    } else {
        (dx.hypot(dy) - arc.r).abs()
    }
}

const SPIRAL_ARCS: [Arc270; 4] = [
    Arc270 { cx: 12.0, cy: 10.0, r: 2.0, ex_x: 1.0, ex_y: 1.0, p1: (12.0, 12.0), p2: (14.0, 10.0) },
    Arc270 { cx: 10.0, cy: 10.0, r: 4.0, ex_x: 1.0, ex_y: -1.0, p1: (14.0, 10.0), p2: (10.0, 6.0) },
    Arc270 { cx: 10.0, cy: 12.0, r: 6.0, ex_x: -1.0, ex_y: -1.0, p1: (10.0, 6.0), p2: (4.0, 12.0) },
    Arc270 { cx: 12.0, cy: 12.0, r: 8.0, ex_x: -1.0, ex_y: 1.0, p1: (4.0, 12.0), p2: (12.0, 20.0) },
];

/// Procedural 32×32 monochrome black+alpha spiral template icon matching uncoil's brand mark.
pub fn macos_template_icon_rgba() -> (Vec<u8>, u32, u32) {
    let size = TEMPLATE_ICON_SIZE as usize;
    let mut rgba = Vec::with_capacity(size * size * 4);
    let view_min = 2.0_f32;
    let view_span = 20.0_f32;
    let step = view_span / TEMPLATE_ICON_SIZE as f32;
    let half_w = 0.95_f32;

    for y in 0..size {
        let py = view_min + (y as f32 + 0.5) * step;
        for x in 0..size {
            let px = view_min + (x as f32 + 0.5) * step;
            let dist = SPIRAL_ARCS.iter().map(|arc| arc_distance(px, py, arc)).fold(f32::INFINITY, f32::min);
            let alpha = (((half_w + 0.5 * step) - dist) / step).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[0, 0, 0, (alpha * 255.0).round() as u8]);
        }
    }
    (rgba, TEMPLATE_ICON_SIZE, TEMPLATE_ICON_SIZE)
}

/// Procedural 32×32 charcoal-and-gold tray icon for Windows/non-macOS matching `128x128.png`.
pub fn windows_tray_icon_rgba() -> (Vec<u8>, u32, u32) {
    let size = TEMPLATE_ICON_SIZE as usize;
    let mut rgba = Vec::with_capacity(size * size * 4);
    let center = TEMPLATE_ICON_SIZE as f32 * 0.5;
    let half_box = 15.0_f32;
    let radius = 7.0_f32;
    let view_min = 0.0_f32;
    let view_span = 24.0_f32;
    let step = view_span / TEMPLATE_ICON_SIZE as f32;
    let half_w = 0.90_f32;

    for y in 0..size {
        let sy = y as f32 + 0.5;
        let py = view_min + sy * step;
        let qy = (sy - center).abs() - (half_box - radius);
        for x in 0..size {
            let sx = x as f32 + 0.5;
            let px = view_min + sx * step;
            let qx = (sx - center).abs() - (half_box - radius);
            let box_dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let bg_a = (0.5 - box_dist).clamp(0.0, 1.0);
            let spiral_dist = SPIRAL_ARCS.iter().map(|arc| arc_distance(px, py, arc)).fold(f32::INFINITY, f32::min);
            let fg_a = (((half_w + 0.5 * step) - spiral_dist) / step).clamp(0.0, 1.0) * bg_a;
            let out_a = fg_a + bg_a * (1.0 - fg_a);
            if out_a <= 0.0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let blend = |fg: f32, bg: f32| ((fg * fg_a + bg * bg_a * (1.0 - fg_a)) / out_a).round() as u8;
                rgba.extend_from_slice(&[
                    blend(216.0, 25.0),
                    blend(177.0, 26.0),
                    blend(104.0, 29.0),
                    (out_a * 255.0).round() as u8,
                ]);
            }
        }
    }
    (rgba, TEMPLATE_ICON_SIZE, TEMPLATE_ICON_SIZE)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMsg {
    Menu(String),
    LeftClick,
    Hover,
}

/// Owned handle keeping the native tray icon alive plus the async receiver for events.
pub struct TrayHandle {
    pub icon: TrayIcon,
    pub rx: async_channel::Receiver<TrayMsg>,
}

/// Create the native tray icon and bridge OS callbacks through `async-channel`.
/// Never blocks inside AppKit / Win32 event handlers.
pub fn create_tray(sig: &TraySignature) -> anyhow::Result<TrayHandle> {
    let (tx, rx) = async_channel::bounded(64);
    let tx_menu = tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let _ = tx_menu.try_send(TrayMsg::Menu(event.id().0.clone()));
    })));
    let tx_icon = tx;
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
            if !cfg!(target_os = "macos") {
                let _ = tx_icon.try_send(TrayMsg::LeftClick);
            }
        }
        TrayIconEvent::Enter { .. } => {
            let _ = tx_icon.try_send(TrayMsg::Hover);
        }
        _ => {}
    }));

    let (rgba, w, h) = if cfg!(target_os = "macos") { macos_template_icon_rgba() } else { windows_tray_icon_rgba() };
    let icon = Icon::from_rgba(rgba, w, h)?;
    let menu = build_menu(sig)?;
    let mut builder = TrayIconBuilder::new()
        .with_id("main")
        .with_tooltip("uncoil")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(cfg!(target_os = "macos"));
    #[cfg(target_os = "macos")]
    {
        builder = builder.with_icon_templated(icon);
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder = builder.with_icon(icon);
    }
    let tray = builder.build()?;
    Ok(TrayHandle { icon: tray, rx })
}

pub fn apply_menu(tray: &TrayIcon, state: &TrayState, sig: TraySignature, force: bool) {
    if !force && !state.needs_refresh(&sig) {
        return;
    }
    if let Ok(menu) = build_menu(&sig) {
        tray.set_menu(Some(Box::new(menu)));
        state.set_shown(sig);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uncoil_core::look::Look;

    #[test]
    fn every_menu_effect_has_a_default_and_round_trips_its_kind() {
        for (kind, _) in EFFECTS {
            let e = default_effect(kind).unwrap_or_else(|| panic!("{kind} has no default"));
            assert_eq!(kind_of(&e).as_deref(), Some(*kind));
        }
        assert!(default_effect("studio").is_none());
    }

    #[test]
    fn menu_names_match_the_window() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../uncoil/src/lib/effects.ts");
        let ts = std::fs::read_to_string(path).unwrap();
        for (kind, label) in EFFECTS {
            assert!(
                ts.contains(&format!("kind: '{kind}', label: '{label}'")),
                "effects.ts has no {kind} named {label}"
            );
        }
    }

    #[test]
    fn remembered_settings_and_brightness_work() {
        let state = TrayState::default();
        let custom: Effect = serde_json::from_str(r#"{"kind":"static","color":[1,2,3]}"#).unwrap();
        state.remember(&custom);
        assert_eq!(state.remembered_effect("static"), Some(custom));
        assert!((state.restore_target() - 1.0).abs() < 1e-6);
        state.remember_brightness(0.42);
        assert!((state.restore_target() - 0.42).abs() < 1e-6);
        state.remember_brightness(0.0);
        assert!((state.restore_target() - 0.42).abs() < 1e-6);
    }

    #[test]
    fn looks_match_config_via_core_shows() {
        let config = Config {
            effect: default_effect("static").unwrap(),
            brightness: 0.75,
            saturation: 0.9,
            ..Config::default()
        };
        let matching = Look {
            name: "Warm".into(),
            effect: default_effect("static").unwrap(),
            brightness: 0.75,
            saturation: 0.9,
            programs: Vec::new(),
        };
        assert!(config.shows(&matching));
        assert!(!config.shows(&Look { brightness: 0.5, ..matching.clone() }));
        assert!(!config.shows(&Look { effect: default_effect("off").unwrap(), ..matching }));
    }

    #[test]
    fn macos_template_icon_is_monochrome_and_non_empty() {
        let (px, w, h) = macos_template_icon_rgba();
        assert_eq!((w, h), (TEMPLATE_ICON_SIZE, TEMPLATE_ICON_SIZE));
        let size = TEMPLATE_ICON_SIZE as usize;
        assert_eq!(px.len(), size * size * 4);
        assert!((0..px.len()).step_by(4).all(|i| px[i] == 0 && px[i + 1] == 0 && px[i + 2] == 0));
        let alpha_at = |x: usize, y: usize| px[(y * size + x) * 4 + 3];
        assert_eq!(alpha_at(0, 0), 0);
        assert_eq!(alpha_at(size - 1, 0), 0);
        assert_eq!(alpha_at(0, size - 1), 0);
        assert_eq!(alpha_at(size - 1, size - 1), 0);
        assert!((0..px.len()).step_by(4).any(|i| px[i + 3] == 255));
    }

    #[test]
    fn windows_tray_icon_has_badge_and_gold_spiral() {
        let (px, w, h) = windows_tray_icon_rgba();
        assert_eq!((w, h), (TEMPLATE_ICON_SIZE, TEMPLATE_ICON_SIZE));
        let size = TEMPLATE_ICON_SIZE as usize;
        assert_eq!(px.len(), size * size * 4);
        let alpha_at = |x: usize, y: usize| px[(y * size + x) * 4 + 3];
        assert_eq!(alpha_at(0, 0), 0);
        assert_eq!(alpha_at(size - 1, 0), 0);
        assert_eq!(alpha_at(0, size - 1), 0);
        assert_eq!(alpha_at(size - 1, size - 1), 0);
        assert!(
            px.as_chunks::<4>().0.iter().any(|p| p[3] == 255 && p[0] <= 30 && p[1] <= 30 && p[2] <= 35),
            "expected opaque dark charcoal badge pixels"
        );
        assert!(
            px.as_chunks::<4>().0.iter().any(|p| p[3] == 255 && p[0] >= 180 && p[1] >= 150 && p[2] <= 120),
            "expected opaque warm gold spiral pixels"
        );
    }

    #[test]
    fn signature_diffing_escapes_and_tracks_studio_and_restore() {
        let state = TrayState::default();
        let config = Config {
            effect: Effect::Studio { layers: vec![] },
            brightness: 0.0,
            looks: vec![Look {
                name: "Chill & Read".into(),
                effect: Effect::Off,
                brightness: 0.0,
                saturation: 1.0,
                programs: Vec::new(),
            }],
            ..Config::default()
        };
        state.remember_brightness(0.65);
        let sig = state.snapshot(&config, true, &[]);
        assert!(sig.studio_item);
        assert_eq!(sig.brightness_pct, 0);
        assert_eq!(sig.restore_pct, Some(65));
        assert_eq!(sig.looks, vec![("Chill & Read".into(), false)]);
        assert!(state.needs_refresh(&sig));
        state.set_shown(sig.clone());
        assert!(!state.needs_refresh(&sig));
        assert!(state.engine_differs(false));
        assert!(!state.engine_differs(true));
    }
}
