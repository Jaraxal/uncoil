//! Effect catalogue, named gel chips, keycap legends, mapping labels/gels, Studio masks,
//! Lighting zone helpers, and experimental check descriptions ported from `apps/uncoil/src/lib/`.

use std::collections::HashSet;
use uncoil_core::color::Rgb;
use uncoil_core::config::Config;
use uncoil_core::device::Kind;
use uncoil_core::effect::{Effect, Mask, StudioLayer};
use uncoil_core::features::Feature;
use uncoil_core::features::dial::DialMode;
use uncoil_core::ipc::{CheckState, MacroInfo};
use uncoil_core::layout::PlacedDevice;

use crate::theme::GelKind;
use crate::tray::{default_effect, kind_of};

pub const MAX_STUDIO_LAYERS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectInput {
    Keys,
    Audio,
}

#[derive(Debug, Clone, Copy)]
pub struct EffectMeta {
    pub kind: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub needs: Option<EffectInput>,
}

pub const EFFECT_CATALOG: &[EffectMeta] = &[
    EffectMeta { kind: "wave", label: "Wave", note: "A rainbow moving across the whole desk", needs: None },
    EffectMeta {
        kind: "spectrum",
        label: "Spectrum",
        note: "Every light fades through the rainbow together",
        needs: None,
    },
    EffectMeta { kind: "breathing", label: "Breathing", note: "Fades in and out, in one or two colours", needs: None },
    EffectMeta { kind: "static", label: "Static", note: "One colour everywhere", needs: None },
    EffectMeta { kind: "starlight", label: "Starlight", note: "Random lights twinkle on and off", needs: None },
    EffectMeta { kind: "fire", label: "Fire", note: "Flames rising from the front of the desk", needs: None },
    EffectMeta { kind: "wheel", label: "Wheel", note: "A rainbow turning around the keyboard", needs: None },
    EffectMeta {
        kind: "reactive",
        label: "Reactive",
        note: "Keys light up when you press them",
        needs: Some(EffectInput::Keys),
    },
    EffectMeta {
        kind: "ripple",
        label: "Ripple",
        note: "Rings spread across the desk from each key you press",
        needs: Some(EffectInput::Keys),
    },
    EffectMeta {
        kind: "audio_meter",
        label: "Audio meter",
        note: "Fills with what your computer is playing",
        needs: Some(EffectInput::Audio),
    },
    EffectMeta { kind: "off", label: "Off", note: "Lights stay dark", needs: None },
];

pub fn effect_meta(kind: &str) -> Option<&'static EffectMeta> {
    EFFECT_CATALOG.iter().find(|e| e.kind == kind)
}

/// Named colour chips from `apps/uncoil/src/lib/effects.ts`.
pub const GEL_SWATCHES: &[(&str, Rgb)] = &[
    ("Warm white", Rgb(0xFF, 0xD9, 0xA8)),
    ("Cool white", Rgb(0xE6, 0xEF, 0xFF)),
    ("Straw", Rgb(0xF3, 0xD3, 0x6B)),
    ("Amber", Rgb(0xE0, 0xA3, 0x3E)),
    ("Primary red", Rgb(0xD7, 0x26, 0x2E)),
    ("Rose pink", Rgb(0xE0, 0x55, 0x9A)),
    ("Lavender", Rgb(0x9A, 0x7C, 0xE0)),
    ("Congo blue", Rgb(0x3A, 0x2F, 0xA0)),
    ("Steel blue", Rgb(0x4D, 0x7F, 0xB8)),
    ("Cyan", Rgb(0x26, 0xC6, 0xDA)),
    ("Teal", Rgb(0x2A, 0x9D, 0x8F)),
    ("Moss green", Rgb(0x6A, 0xA8, 0x4F)),
];

pub fn feature_name(f: Feature) -> &'static str {
    match f {
        Feature::Lighting => "Lighting",
        Feature::HwEffects => "Built-in effects",
        Feature::Keymap => "Key remapping",
        Feature::Profiles => "Onboard profiles",
        Feature::Dial => "Command dial",
        Feature::Oled => "Screen",
        Feature::Dpi => "DPI",
        Feature::PollRate => "Polling rate",
        Feature::Power => "Battery and sleep",
        Feature::Scroll => "Scroll wheel",
        Feature::Actuation => "Actuation point",
        Feature::Macros => "Macros",
    }
}

pub fn state_name(s: CheckState) -> &'static str {
    match s {
        CheckState::Passed => "Passed",
        CheckState::Failed => "Failed",
        CheckState::Untested => "Not run yet",
        CheckState::NotNeeded => "Not needed",
    }
}

pub fn check_reads(f: Feature, kind: Kind) -> &'static str {
    match f {
        Feature::Keymap => {
            if kind == Kind::Mouse {
                "what the left and right buttons do"
            } else {
                "what P, A and Esc do"
            }
        }
        Feature::Profiles => "the list of onboard profiles",
        Feature::Dpi => "the current DPI",
        Feature::PollRate => "the polling rate",
        Feature::Power => "the battery level and sleep settings",
        Feature::Scroll => "the scroll wheel settings",
        Feature::Dial => "the dial mode",
        Feature::Oled => "the screen settings",
        Feature::Actuation => "the actuation points of P, A and Esc",
        Feature::Lighting | Feature::HwEffects => "the lighting layout the device reports",
        Feature::Macros => "the list of macros stored on the device",
    }
}

pub fn join_words(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        many => format!("{} and {}", many[..many.len() - 1].join(", "), many[many.len() - 1]),
    }
}

pub fn dial_mode_label(mode: DialMode) -> &'static str {
    match mode {
        DialMode::Volume => "Volume",
        DialMode::TrackSelector => "Track select",
        DialMode::OledBrightness => "Screen brightness",
        DialMode::LightingBrightness => "Lighting brightness",
        DialMode::SwitchApps => "Switch apps",
        DialMode::Zoom => "Zoom",
        DialMode::TrackJogging => "Track jog",
        DialMode::ScrollVertical => "Scroll",
        DialMode::ScrollHorizontal => "Scroll sideways",
    }
}

pub fn legend_for(name: &str) -> &str {
    let is_mac = cfg!(target_os = "macos");
    match name {
        "Escape" => "Esc",
        "Delete" => "Del",
        "Insert" => "Ins",
        "Page Up" => "PgUp",
        "Page Down" => "PgDn",
        "Caps Lock" => "Caps",
        "Left Shift" | "Right Shift" => "Shift",
        "Left Control" | "Right Control" => "Ctrl",
        "Left Windows" | "Right Windows" => {
            if is_mac {
                "Cmd"
            } else {
                "Win"
            }
        }
        "Left Alt" | "Right Alt" => {
            if is_mac {
                "Opt"
            } else {
                "Alt"
            }
        }
        "Right Fn" => "Fn",
        "Up Arrow" => "↑",
        "Down Arrow" => "↓",
        "Left Arrow" => "←",
        "Right Arrow" => "→",
        "Space" => "",
        other => other,
    }
}

pub fn friendly_key_name(name: &str) -> String {
    if cfg!(target_os = "macos") {
        match name {
            "Left Windows" => return "Left Windows (⌘ Command)".into(),
            "Right Windows" => return "Right Windows (⌘ Command)".into(),
            "Left Alt" => return "Left Alt (⌥ Option)".into(),
            "Right Alt" => return "Right Alt (⌥ Option)".into(),
            _ => {}
        }
    }
    name.to_string()
}

pub fn mouse_button_label(button: u8) -> String {
    match button {
        1 => "Left click".into(),
        2 => "Right click".into(),
        3 => "Middle click".into(),
        4 => "Back".into(),
        5 => "Forward".into(),
        9 => "Wheel up".into(),
        10 => "Wheel down".into(),
        104 => "Wheel tilt left".into(),
        105 => "Wheel tilt right".into(),
        n => format!("Mouse button {n}"),
    }
}

pub fn key_title(name: &str) -> String {
    if name.len() <= 3 {
        return name.to_string();
    }
    let lower = name.to_ascii_lowercase().replace('_', " ");
    let mut out = String::with_capacity(lower.len());
    let mut first = true;
    for word in lower.split(' ') {
        if !first {
            out.push(' ');
        }
        match word {
            "dpi" => out.push_str("DPI"),
            "oled" => out.push_str("OLED"),
            "usb" => out.push_str("USB"),
            "led" => out.push_str("LED"),
            "kp" => out.push_str("KP"),
            w if first => {
                let mut chs = w.chars();
                if let Some(c) = chs.next() {
                    out.extend(c.to_uppercase());
                    out.push_str(chs.as_str());
                }
            }
            w => out.push_str(w),
        }
        first = false;
    }
    out
}

pub fn bw_razer_label(code: u8) -> Option<(&'static str, &'static str, GelKind)> {
    Some(match code {
        1 => ("Fn held", "Fn", GelKind::System),
        3 => ("Game mode", "Game", GelKind::Media),
        4 => ("Macro record", "Macro", GelKind::Media),
        8 => ("Backlight up", "Lit +", GelKind::Light),
        9 => ("Backlight down", "Lit −", GelKind::Light),
        11 => ("Low power mode", "Eco", GelKind::System),
        76 => ("System sleep", "Sleep", GelKind::System),
        82 => ("Dial click", "Dial", GelKind::Media),
        83 => ("Next", "Next", GelKind::Media),
        84 => ("Previous", "Prev", GelKind::Media),
        85 => ("Play/pause", "Play", GelKind::Media),
        96 => ("Dial", "Dial", GelKind::Media),
        _ => return None,
    })
}

pub fn gel_for_spec(spec: &str, changed: bool, device_id: &str) -> Option<GelKind> {
    if !changed {
        return None;
    }
    let mut parts = spec.split_whitespace();
    let head = parts.next()?.to_ascii_lowercase();
    let first = parts.next();
    match head.as_str() {
        "razer" => {
            if device_id == "razer-blackwidow-v4-pro-75"
                && let Some(code) = first.and_then(|s| s.parse::<u8>().ok())
                && let Some((_, _, gel)) = bw_razer_label(code)
            {
                return Some(gel);
            }
            Some(GelKind::System)
        }
        "power" | "profile" | "dpi" | "shortcut" => Some(GelKind::System),
        "lighting" => Some(GelKind::Light),
        "media" | "macro" => Some(GelKind::Media),
        "key" => {
            if let Some(tok) = first {
                match tok.to_ascii_uppercase().as_str() {
                    "MUTE" | "VOLUME_UP" | "VOLUME_DOWN" => return Some(GelKind::Media),
                    "POWER" => return Some(GelKind::System),
                    _ => {}
                }
            }
            Some(GelKind::Yours)
        }
        _ => Some(GelKind::Yours),
    }
}

pub fn short_label_for_spec(spec: &str, device_id: &str) -> String {
    let mut parts = spec.split_whitespace();
    let Some(head) = parts.next() else { return String::new() };
    let rest: Vec<&str> = parts.collect();
    match head.to_ascii_lowercase().as_str() {
        "off" | "none" | "disabled" => "Off".into(),
        "button" | "mouse" => {
            let n = rest.first().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            mouse_button_label(n).split(' ').next().unwrap_or("Btn").to_string()
        }
        "razer" => {
            if device_id == "razer-blackwidow-v4-pro-75"
                && let Some(code) = rest.first().and_then(|s| s.parse::<u8>().ok())
                && let Some((_, cap, _)) = bw_razer_label(code)
            {
                return cap.into();
            }
            "Custom".into()
        }
        "dpi" => "DPI".into(),
        "profile" => "Prof".into(),
        "shortcut" => "Scroll".into(),
        "media" => "Media".into(),
        "macro" | "play-macro" | "hold-macro" | "toggle-macro" | "step-macro" => "Macro".into(),
        "lighting" => "Light".into(),
        "power" => "Power".into(),
        "key" => {
            let key = rest.iter().find(|t| !t.starts_with('+')).copied().unwrap_or("NONE");
            let base = match key.to_ascii_uppercase().as_str() {
                "PRINT_SCREEN" => "PrtSc".into(),
                "SCROLL_LOCK" => "ScrLk".into(),
                "PAGE_UP" => "PgUp".into(),
                "PAGE_DOWN" => "PgDn".into(),
                "BACKSPACE" => "Bksp".into(),
                "CAPS_LOCK" => "Caps".into(),
                "ESCAPE" => "Esc".into(),
                "DELETE" => "Del".into(),
                "INSERT" => "Ins".into(),
                "APPLICATION" => "Menu".into(),
                "VOLUME_UP" => "Vol+".into(),
                "VOLUME_DOWN" => "Vol−".into(),
                "SPACE" => "Space".into(),
                "ENTER" => "Enter".into(),
                "NONE" => "—".into(),
                "RIGHT" => "→".into(),
                "LEFT" => "←".into(),
                "UP" => "↑".into(),
                "DOWN" => "↓".into(),
                k if k.len() <= 4 => k.to_string(),
                k => key_title(k).chars().take(5).collect(),
            };
            let mods: String = rest
                .iter()
                .filter_map(|t| t.strip_prefix('+'))
                .map(|m| {
                    let prefix = if m.starts_with('r') { "R" } else { "" };
                    let letter = m.chars().nth(1).map(|c| c.to_ascii_uppercase()).unwrap_or('M');
                    format!("{prefix}{letter}")
                })
                .collect();
            if mods.is_empty() {
                base
            } else if key.eq_ignore_ascii_case("NONE") {
                mods
            } else {
                format!("{mods}+{base}")
            }
        }
        other => other.to_string(),
    }
}

pub fn action_name_for_spec(spec: &str, description: &str, device_id: &str) -> String {
    action_name_with_macros(spec, description, device_id, &[])
}

pub fn action_name_with_macros(spec: &str, description: &str, device_id: &str, macros: &[MacroInfo]) -> String {
    let norm = spec.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    match norm.as_str() {
        "dpi 6" => return "Next DPI stage".into(),
        "dpi 5 1 144 1 144" => return "DPI clutch (400 DPI)".into(),
        "profile 4" => return "Next profile".into(),
        "shortcut 1" => return "Scroll wheel mode".into(),
        "off" => return "Does nothing".into(),
        _ => {}
    }
    if let Ok(uncoil_core::features::keymap::Function::Macro { function, data }) =
        uncoil_core::features::keymap::Function::parse_spec(spec)
    {
        let id = (data.len() >= 2).then(|| u16::from_be_bytes([data[0], data[1]]));
        let name = id
            .and_then(|mid| macros.iter().find(|m| m.id == mid))
            .map(|m| if m.name.trim().is_empty() { format!("Macro {}", m.id) } else { format!("“{}”", m.name) });
        let target = name.unwrap_or_else(|| id.map(|mid| format!("macro {mid}")).unwrap_or_else(|| "macro".into()));
        return match function {
            3 => match data.get(2) {
                None | Some(0 | 1) => format!("Plays {target}"),
                Some(n) => format!("Plays {target}, {n} times"),
            },
            4 => format!("Plays {target} while held"),
            5 => format!("Plays {target} until pressed again"),
            15 => format!("Plays {target}, one key per press"),
            _ => format!("Plays {target}"),
        };
    }
    let mut parts = spec.split_whitespace();
    let head = parts.next().unwrap_or_default().to_ascii_lowercase();
    let first = parts.next();
    match head.as_str() {
        "razer" => {
            if device_id == "razer-blackwidow-v4-pro-75"
                && let Some(code) = first.and_then(|s| s.parse::<u8>().ok())
                && let Some((name, _, _)) = bw_razer_label(code)
            {
                return name.into();
            }
            "Custom firmware action".into()
        }
        "button" | "mouse" => {
            let n = first.and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
            mouse_button_label(n)
        }
        "dpi" => match first.and_then(|s| s.parse::<u8>().ok()) {
            Some(5) => "DPI clutch (hold for slow aim)".into(),
            Some(6) => "Next DPI stage".into(),
            Some(7) => "Previous DPI stage".into(),
            _ => "DPI change".into(),
        },
        "profile" => "Next profile".into(),
        "shortcut" => "Scroll wheel mode".into(),
        _ => description.split(" (").next().unwrap_or(description).to_string(),
    }
}

/// Modifier metadata in canonical `keymap.rs` bit order (PR #75 parity).
#[derive(Debug, Clone, Copy)]
pub struct ModifierMeta {
    pub spec: &'static str,
    pub side: &'static str,
    pub label: &'static str,
    pub full_label: &'static str,
    pub aliases: &'static str,
}

pub fn modifiers_catalog() -> [ModifierMeta; 8] {
    let is_mac = cfg!(target_os = "macos");
    [
        ModifierMeta {
            spec: "lctrl",
            side: "left",
            label: "L Ctrl",
            full_label: "Left Control",
            aliases: "ctrl control lctrl left ctrl",
        },
        ModifierMeta {
            spec: "lshift",
            side: "left",
            label: "L Shift",
            full_label: "Left Shift",
            aliases: "shift lshift left shift",
        },
        ModifierMeta {
            spec: "lalt",
            side: "left",
            label: if is_mac { "L Opt" } else { "L Alt" },
            full_label: if is_mac { "Left Alt (⌥ Option)" } else { "Left Alt" },
            aliases: "alt opt option lalt left alt left opt left option",
        },
        ModifierMeta {
            spec: "lwin",
            side: "left",
            label: if is_mac { "L Cmd" } else { "L Win" },
            full_label: if is_mac { "Left Windows (⌘ Command)" } else { "Left Windows" },
            aliases: "win windows cmd command meta super lwin left win left cmd left command",
        },
        ModifierMeta {
            spec: "rctrl",
            side: "right",
            label: "R Ctrl",
            full_label: "Right Control",
            aliases: "ctrl control rctrl right ctrl",
        },
        ModifierMeta {
            spec: "rshift",
            side: "right",
            label: "R Shift",
            full_label: "Right Shift",
            aliases: "shift rshift right shift",
        },
        ModifierMeta {
            spec: "ralt",
            side: "right",
            label: if is_mac { "R Opt" } else { "R Alt" },
            full_label: if is_mac { "Right Alt (⌥ Option)" } else { "Right Alt" },
            aliases: "alt altgr opt option ralt right alt right opt right option",
        },
        ModifierMeta {
            spec: "rwin",
            side: "right",
            label: if is_mac { "R Cmd" } else { "R Win" },
            full_label: if is_mac { "Right Windows (⌘ Command)" } else { "Right Windows" },
            aliases: "win windows cmd command meta super rwin right win right cmd right command",
        },
    ]
}

const MOD_ORDER: &[&str] = &["lctrl", "lshift", "lalt", "lwin", "rctrl", "rshift", "ralt", "rwin"];

/// Sort and deduplicate modifier specs in canonical bit order matching `keymap.rs`.
pub fn order_modifiers(mods: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for &m in MOD_ORDER {
        if mods.iter().any(|x| x.eq_ignore_ascii_case(m)) {
            out.push(m.to_string());
        }
    }
    out
}

/// Format a canonical `key` spec: standalone `key +<mod>` or chord `key +<mod> <USAGE>` (no empty mod+NONE).
pub fn format_key_spec(mods: &[String], usage: Option<&str>) -> Option<String> {
    let mod_refs: Vec<&str> = mods.iter().map(String::as_str).collect();
    let ordered = order_modifiers(&mod_refs);
    let clean_usage = usage.map(str::trim).filter(|u| !u.is_empty() && !u.eq_ignore_ascii_case("NONE"));
    match (ordered.is_empty(), clean_usage) {
        (true, None) => None,
        (true, Some(u)) => Some(format!("key {}", u.to_ascii_uppercase())),
        (false, None) => Some(format!("key {}", ordered.iter().map(|m| format!("+{m}")).collect::<Vec<_>>().join(" "))),
        (false, Some(u)) => Some(format!(
            "key {} {}",
            ordered.iter().map(|m| format!("+{m}")).collect::<Vec<_>>().join(" "),
            u.to_ascii_uppercase()
        )),
    }
}

/// Parse a `key ...` spec into `(ordered_mods, optional_usage)`.
pub fn parse_key_mods_and_usage(spec: &str) -> Option<(Vec<String>, Option<String>)> {
    let mut parts = spec.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("key") {
        return None;
    }
    let mut mods: Vec<&str> = Vec::new();
    let mut usage: Option<String> = None;
    for tok in parts {
        if let Some(m) = tok.strip_prefix('+') {
            mods.push(m);
        } else if !tok.eq_ignore_ascii_case("NONE") {
            usage = Some(tok.to_ascii_uppercase());
        }
    }
    Some((order_modifiers(&mods), usage))
}

/// Format a canonical macro spec from `(mode, macro_id, times)`.
pub fn format_macro_spec(mode: u8, id: u16, times: u8) -> String {
    match mode {
        4 => format!("hold-macro {id}"),
        5 => format!("toggle-macro {id}"),
        15 => format!("step-macro {id}"),
        _ => format!("play-macro {id} {}", times.max(1)),
    }
}

/// Parse a macro spec (`macro ...` or `play-macro`/`hold-macro`/`toggle-macro`/`step-macro`) into `(id, mode, times)`.
pub fn parse_macro_spec(spec: &str) -> Option<(u16, u8, u8)> {
    match uncoil_core::features::keymap::Function::parse_spec(spec).ok()? {
        uncoil_core::features::keymap::Function::Macro { function, data } if data.len() >= 2 => {
            let id = u16::from_be_bytes([data[0], data[1]]);
            let times = if function == 3 { data.get(2).copied().unwrap_or(1).max(1) } else { 1 };
            Some((id, function, times))
        }
        _ => None,
    }
}

/// Map a GPUI `Keystroke::key` token to a HID usage name recognized by `keymap.rs`.
pub fn gpui_key_to_hid_usage(key: &str) -> Option<String> {
    let k = key.trim().to_ascii_lowercase();
    if k.len() == 1 {
        let ch = k.as_bytes()[0];
        if ch.is_ascii_alphanumeric() {
            return Some((ch as char).to_ascii_uppercase().to_string());
        }
    }
    if let Some(num) = k.strip_prefix('f')
        && let Ok(n) = num.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let mapped = match k.as_str() {
        "enter" | "return" => "ENTER",
        "escape" | "esc" => "ESCAPE",
        "backspace" => "BACKSPACE",
        "tab" => "TAB",
        "space" => "SPACE",
        "-" | "minus" => "MINUS",
        "=" | "equal" => "EQUAL",
        "[" | "bracketleft" => "LEFT_BRACKET",
        "]" | "bracketright" => "RIGHT_BRACKET",
        "\\" | "backslash" => "BACKSLASH",
        ";" | "semicolon" => "SEMICOLON",
        "'" | "quote" => "APOSTROPHE",
        "`" | "backquote" => "GRAVE",
        "," | "comma" => "COMMA",
        "." | "period" => "PERIOD",
        "/" | "slash" => "SLASH",
        "capslock" => "CAPS_LOCK",
        "printscreen" | "prtscn" => "PRINT_SCREEN",
        "scrolllock" => "SCROLL_LOCK",
        "pause" => "PAUSE",
        "insert" => "INSERT",
        "home" => "HOME",
        "pageup" => "PAGE_UP",
        "delete" => "DELETE",
        "end" => "END",
        "pagedown" => "PAGE_DOWN",
        "right" => "RIGHT",
        "left" => "LEFT",
        "down" => "DOWN",
        "up" => "UP",
        "numlock" => "NUM_LOCK",
        "contextmenu" | "menu" => "APPLICATION",
        "audiovolumemute" | "volumemute" => "MUTE",
        "audiovolumeup" | "volumeup" => "VOLUME_UP",
        "audiovolumedown" | "volumedown" => "VOLUME_DOWN",
        _ => return None,
    };
    Some(mapped.to_string())
}

/// Convert a GPUI `Keystroke` into `(ordered_mods, hid_usage)` for local shortcut capture.
/// Returns `None` for bare modifier presses or unsupported keys.
pub fn capture_gpui_keystroke(ks: &gpui::Keystroke) -> Option<(Vec<String>, String)> {
    let usage = gpui_key_to_hid_usage(&ks.key)?;
    let mut mods = Vec::new();
    if ks.modifiers.control {
        mods.push("lctrl");
    }
    if ks.modifiers.shift {
        mods.push("lshift");
    }
    if ks.modifiers.alt {
        mods.push("lalt");
    }
    if ks.modifiers.platform {
        mods.push("lwin");
    }
    Some((order_modifiers(&mods), usage))
}

/// Picker option for Keys / Buttons view.
#[derive(Debug, Clone)]
pub struct ActionOption {
    pub group: &'static str,
    pub label: String,
    pub spec: String,
    pub search_text: String,
}

pub fn build_action_options(features: &[Feature], is_mouse: bool, macros: &[MacroInfo]) -> Vec<ActionOption> {
    let mut out = Vec::new();
    let mut push = |group: &'static str, label: String, spec: String, extra: &str| {
        let search_text = format!("{} {} {} {}", group, label, spec, extra).to_ascii_lowercase();
        out.push(ActionOption { group, label, spec, search_text });
    };

    push("Disabled", "Does nothing (disable)".into(), "off".into(), "off disable none");

    for m in macros {
        let lbl = if m.name.trim().is_empty() { format!("Macro {}", m.id) } else { m.name.clone() };
        push("Macros", lbl, format_macro_spec(3, m.id, 1), "macro stored onboard");
    }

    if is_mouse || features.contains(&Feature::Keymap) {
        for (val, label) in [
            (1, "Left click"),
            (2, "Right click"),
            (3, "Middle click"),
            (4, "Back"),
            (5, "Forward"),
            (9, "Wheel up"),
            (10, "Wheel down"),
            (104, "Wheel tilt left"),
            (105, "Wheel tilt right"),
        ] {
            if is_mouse {
                push("Mouse buttons", label.into(), format!("button {val}"), "mouse click wheel");
            }
        }
    }

    if features.contains(&Feature::Dpi) {
        push("Device actions", "Next DPI stage".into(), "dpi 6".into(), "dpi sensitivity");
        push("Device actions", "DPI clutch (400 DPI)".into(), "dpi 5 1 144 1 144".into(), "dpi sniper clutch");
    }
    if features.contains(&Feature::Profiles) && is_mouse {
        push("Device actions", "Next profile".into(), "profile 4".into(), "profile switch");
    }
    if features.contains(&Feature::Scroll) && is_mouse {
        push("Device actions", "Scroll wheel mode".into(), "shortcut 1".into(), "scroll free spin tactile");
    }

    for ch in 'A'..='Z' {
        push("Letters", ch.to_string(), format!("key {ch}"), "letter");
    }
    for ch in '0'..='9' {
        push("Numbers", ch.to_string(), format!("key {ch}"), "digit number");
    }
    for n in 1..=24 {
        push("Function", format!("F{n}"), format!("key F{n}"), "function");
    }
    for (usage, alias) in [
        ("ENTER", "return"),
        ("ESCAPE", "esc"),
        ("BACKSPACE", "bksp delete"),
        ("TAB", ""),
        ("SPACE", "spacebar"),
        ("CAPS_LOCK", "caps"),
        ("PRINT_SCREEN", "prtsc screenshot"),
        ("SCROLL_LOCK", "scrlk"),
        ("PAUSE", ""),
        ("INSERT", "ins"),
        ("HOME", ""),
        ("PAGE_UP", "pgup"),
        ("DELETE", "del"),
        ("END", ""),
        ("PAGE_DOWN", "pgdn"),
        ("RIGHT", "arrow"),
        ("LEFT", "arrow"),
        ("DOWN", "arrow"),
        ("UP", "arrow"),
        ("APPLICATION", "menu context"),
    ] {
        push("Editing and navigation", key_title(usage), format!("key {usage}"), alias);
    }
    for usage in [
        "MINUS",
        "EQUAL",
        "LEFT_BRACKET",
        "RIGHT_BRACKET",
        "BACKSLASH",
        "SEMICOLON",
        "APOSTROPHE",
        "GRAVE",
        "COMMA",
        "PERIOD",
        "SLASH",
    ] {
        push("Symbols", key_title(usage), format!("key {usage}"), "symbol");
    }
    for (usage, alias) in [
        ("MUTE", "vol volume audio"),
        ("VOLUME_UP", "vol+ volume audio"),
        ("VOLUME_DOWN", "vol- volume audio"),
        ("POWER", "sleep system"),
    ] {
        push("Media", key_title(usage), format!("key {usage}"), alias);
    }
    for m in modifiers_catalog() {
        push("Modifiers", m.full_label.into(), format!("key +{}", m.spec), m.aliases);
    }
    out
}

// ---- Studio masks & quick-select presets -------------------------------------------------------

pub type LightPair = (String, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyGroupPreset {
    Wasd,
    Arrows,
    FRow,
    Numbers,
    Letters,
    Modifiers,
    Underglow,
    Logo,
}

impl KeyGroupPreset {
    pub const ALL: [KeyGroupPreset; 8] = [
        Self::Wasd,
        Self::Arrows,
        Self::FRow,
        Self::Numbers,
        Self::Letters,
        Self::Modifiers,
        Self::Underglow,
        Self::Logo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wasd => "WASD",
            Self::Arrows => "Arrows",
            Self::FRow => "Function row",
            Self::Numbers => "Number row",
            Self::Letters => "Letters",
            Self::Modifiers => "Modifiers",
            Self::Underglow => "Underglow",
            Self::Logo => "Logo",
        }
    }
}

pub fn lights_of_mask(mask: &Mask) -> Vec<LightPair> {
    match mask {
        Mask::Lights { lights } => lights.clone(),
        Mask::Keys { device, shapes } => shapes.iter().map(|s| (device.clone(), s.clone())).collect(),
        _ => Vec::new(),
    }
}

pub fn marked_set(mask: &Mask) -> HashSet<String> {
    lights_of_mask(mask).into_iter().map(|(d, s)| format!("{d}/{s}")).collect()
}

pub fn paint_mask(mask: &Mask, light: LightPair, add: bool) -> Mask {
    let mut list = lights_of_mask(mask);
    let has = list.iter().any(|l| l == &light);
    if add && !has {
        list.push(light);
    } else if !add && has {
        list.retain(|l| l != &light);
    }
    Mask::Lights { lights: list }
}

pub fn paint_many(mask: &Mask, lights: &[LightPair], add: bool) -> Mask {
    let mut list = lights_of_mask(mask);
    if add {
        let mut seen: HashSet<LightPair> = list.iter().cloned().collect();
        for l in lights {
            if seen.insert(l.clone()) {
                list.push(l.clone());
            }
        }
    } else {
        let remove: HashSet<&LightPair> = lights.iter().collect();
        list.retain(|l| !remove.contains(l));
    }
    Mask::Lights { lights: list }
}

pub fn invert_lights(mask: &Mask, desk: &[PlacedDevice]) -> Mask {
    let current: HashSet<LightPair> = lights_of_mask(mask).into_iter().collect();
    let mut out = Vec::new();
    for d in desk {
        if d.id.starts_with("openrgb:") {
            continue;
        }
        for s in &d.shapes {
            let pair = (d.id.clone(), s.name.clone());
            if !current.contains(&pair) {
                out.push(pair);
            }
        }
    }
    Mask::Lights { lights: out }
}

pub fn shapes_in_rect(desk: &[(Kind, PlacedDevice)], rect: (f32, f32, f32, f32)) -> Vec<LightPair> {
    let rx0 = rect.0.min(rect.2);
    let rx1 = rect.0.max(rect.2);
    let ry0 = rect.1.min(rect.3);
    let ry1 = rect.1.max(rect.3);
    let mut out = Vec::new();
    for (kind, d) in desk {
        if d.id.starts_with("openrgb:") {
            continue;
        }
        if *kind == Kind::Mousemat && d.shapes.len() == 1 {
            continue;
        }
        for s in &d.shapes {
            let hw = (if s.is_key { s.w } else { s.w.max(0.5) }) * 0.5;
            let hh = (if s.is_key { s.h } else { s.h.max(0.5) }) * 0.5;
            if s.x + hw >= rx0 && s.x - hw <= rx1 && s.y + hh >= ry0 && s.y - hh <= ry1 {
                out.push((d.id.clone(), s.name.clone()));
            }
        }
    }
    for (kind, d) in desk {
        if d.id.starts_with("openrgb:") || *kind != Kind::Mousemat || d.shapes.len() != 1 {
            continue;
        }
        let hits_box = d.x + d.w >= rx0 && d.x <= rx1 && d.y + d.h >= ry0 && d.y <= ry1;
        if !hits_box {
            continue;
        }
        let pad = 0.5;
        let strictly_inside = rx0 > d.x + pad && rx1 < d.x + d.w - pad && ry0 > d.y + pad && ry1 < d.y + d.h - pad;
        if out.is_empty() || !strictly_inside {
            out.push((d.id.clone(), d.shapes[0].name.clone()));
        }
    }
    out
}

pub fn lights_for_preset(desk: &[(Kind, PlacedDevice)], preset: KeyGroupPreset) -> Vec<LightPair> {
    let mut out = Vec::new();
    for (kind, d) in desk {
        if d.id.starts_with("openrgb:") {
            continue;
        }
        for s in &d.shapes {
            let matched = match preset {
                KeyGroupPreset::Wasd => {
                    *kind == Kind::Keyboard && s.is_key && matches!(s.name.as_str(), "W" | "A" | "S" | "D")
                }
                KeyGroupPreset::Arrows => {
                    *kind == Kind::Keyboard
                        && s.is_key
                        && matches!(
                            s.name.as_str(),
                            "Up Arrow" | "Down Arrow" | "Left Arrow" | "Right Arrow" | "Up" | "Down" | "Left" | "Right"
                        )
                }
                KeyGroupPreset::FRow => {
                    *kind == Kind::Keyboard
                        && s.is_key
                        && s.name
                            .strip_prefix('F')
                            .and_then(|n| n.parse::<u8>().ok())
                            .is_some_and(|n| (1..=24).contains(&n))
                }
                KeyGroupPreset::Numbers => {
                    *kind == Kind::Keyboard && s.is_key && s.name.len() == 1 && s.name.as_bytes()[0].is_ascii_digit()
                }
                KeyGroupPreset::Letters => {
                    *kind == Kind::Keyboard
                        && s.is_key
                        && s.name.len() == 1
                        && s.name.as_bytes()[0].is_ascii_uppercase()
                }
                KeyGroupPreset::Modifiers => {
                    *kind == Kind::Keyboard
                        && s.is_key
                        && matches!(
                            s.name.as_str(),
                            "Left Shift"
                                | "Right Shift"
                                | "Left Control"
                                | "Right Control"
                                | "Left Alt"
                                | "Right Alt"
                                | "Left Windows"
                                | "Right Windows"
                                | "Left Fn"
                                | "Right Fn"
                                | "Fn"
                                | "Caps Lock"
                                | "Tab"
                                | "Menu"
                        )
                }
                KeyGroupPreset::Underglow => {
                    !s.is_key
                        && (s.name.starts_with("LU")
                            || s.name.starts_with("RU")
                            || s.name.starts_with("WR")
                            || s.name.starts_with("Strip")
                            || s.name.starts_with("Underglow")
                            || s.name.starts_with("Edge")
                            || s.name.starts_with("Base"))
                }
                KeyGroupPreset::Logo => s.name.eq_ignore_ascii_case("Logo"),
            };
            if matched {
                out.push((d.id.clone(), s.name.clone()));
            }
        }
    }
    out
}

pub fn coverage_label(mask: &Mask, name_of: impl Fn(&str) -> String) -> String {
    match mask {
        Mask::All => "Whole desk".into(),
        Mask::Devices { ids } => {
            if ids.is_empty() {
                "No devices yet".into()
            } else {
                ids.iter().map(|id| name_of(id)).collect::<Vec<_>>().join(", ")
            }
        }
        m => {
            let list = lights_of_mask(m);
            if list.is_empty() {
                return "No lights picked yet".into();
            }
            let mut devs: Vec<String> = Vec::new();
            for (d, _) in &list {
                if !devs.contains(d) {
                    devs.push(d.clone());
                }
            }
            let where_str = if devs.len() > 2 {
                format!("{} devices", devs.len())
            } else {
                devs.iter().map(|id| name_of(id)).collect::<Vec<_>>().join(" and ")
            };
            let word = if list.len() == 1 { "light" } else { "lights" };
            format!("{} {word} on {where_str}", list.len())
        }
    }
}

// ---- Lighting zone helpers ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightingTarget {
    Desk,
    Device(String),
    Lights,
}

pub fn is_zonable(config: &Config) -> bool {
    let Effect::Studio { layers } = &config.effect else { return true };
    let Some((base, rest)) = layers.split_first() else { return false };
    if base.mask != Mask::All || !base.enabled || base.opacity < 1.0 {
        return false;
    }
    let mut seen_lights = false;
    let mut seen_ids = HashSet::new();
    for l in rest {
        if !l.enabled || l.opacity < 1.0 {
            return false;
        }
        match &l.mask {
            Mask::All => return false,
            Mask::Lights { .. } | Mask::Keys { .. } => {
                if seen_lights {
                    return false;
                }
                seen_lights = true;
            }
            Mask::Devices { ids } => {
                if seen_lights {
                    return false;
                }
                for id in ids {
                    if !seen_ids.insert(id.clone()) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

pub fn base_effect(config: &Config) -> &Effect {
    match &config.effect {
        Effect::Studio { layers } if !layers.is_empty() => &layers[0].effect,
        e => e,
    }
}

pub fn effect_for_target(config: &Config, target: &LightingTarget) -> Effect {
    match target {
        LightingTarget::Desk => base_effect(config).clone(),
        LightingTarget::Lights => match &config.effect {
            Effect::Studio { layers } => layers
                .iter()
                .skip(1)
                .find(|l| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
                .map(|l| l.effect.clone())
                .unwrap_or_else(|| base_effect(config).clone()),
            e => e.clone(),
        },
        LightingTarget::Device(id) => match &config.effect {
            Effect::Studio { layers } => layers
                .iter()
                .skip(1)
                .rev()
                .find(|l| matches!(&l.mask, Mask::Devices { ids } if ids.iter().any(|x| x == id)))
                .map(|l| l.effect.clone())
                .unwrap_or_else(|| base_effect(config).clone()),
            e => e.clone(),
        },
    }
}

pub fn has_custom_zone(config: &Config, target: &LightingTarget) -> bool {
    let Effect::Studio { layers } = &config.effect else { return false };
    match target {
        LightingTarget::Desk => false,
        LightingTarget::Lights => {
            layers.iter().skip(1).any(|l| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
        }
        LightingTarget::Device(id) => {
            layers.iter().skip(1).any(|l| matches!(&l.mask, Mask::Devices { ids } if ids.iter().any(|x| x == id)))
        }
    }
}

pub fn ensure_zone_mut<'a>(
    config: &'a mut Config,
    target: &LightingTarget,
    device_name: impl Fn(&str) -> String,
) -> Option<&'a mut Effect> {
    if *target == LightingTarget::Desk {
        let is_nonempty_studio = matches!(&config.effect, Effect::Studio { layers } if !layers.is_empty());
        if is_nonempty_studio {
            let Effect::Studio { layers } = &mut config.effect else { unreachable!() };
            return Some(&mut layers[0].effect);
        }
        return Some(&mut config.effect);
    }
    if !matches!(config.effect, Effect::Studio { .. }) {
        let base = config.effect.clone();
        config.effect = Effect::Studio {
            layers: vec![StudioLayer {
                name: "Whole desk".into(),
                enabled: true,
                opacity: 1.0,
                effect: base,
                mask: Mask::All,
            }],
        };
    }
    let Effect::Studio { layers } = &mut config.effect else { return None };
    match target {
        LightingTarget::Desk => Some(&mut layers[0].effect),
        LightingTarget::Lights => {
            if let Some(idx) = layers
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, l)| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
                .map(|(i, _)| i)
            {
                return Some(&mut layers[idx].effect);
            }
            if layers.len() >= MAX_STUDIO_LAYERS {
                return None;
            }
            let base = layers[0].effect.clone();
            layers.push(StudioLayer {
                name: "Picked lights".into(),
                enabled: true,
                opacity: 1.0,
                effect: base,
                mask: Mask::Lights { lights: Vec::new() },
            });
            layers.last_mut().map(|l| &mut l.effect)
        }
        LightingTarget::Device(id) => {
            if let Some(idx) = layers
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, l)| matches!(&l.mask, Mask::Devices { ids } if ids.as_slice() == [id.as_str()]))
                .map(|(i, _)| i)
            {
                return Some(&mut layers[idx].effect);
            }
            let from = layers
                .iter()
                .skip(1)
                .rev()
                .find(|l| matches!(&l.mask, Mask::Devices { ids } if ids.iter().any(|x| x == id)))
                .map(|l| l.effect.clone())
                .unwrap_or_else(|| layers[0].effect.clone());
            // Remove this device from any other device zone layer first.
            for i in (1..layers.len()).rev() {
                if let Mask::Devices { ids } = &mut layers[i].mask {
                    ids.retain(|x| x != id);
                    if ids.is_empty() {
                        layers.remove(i);
                    }
                }
            }
            if layers.len() >= MAX_STUDIO_LAYERS {
                return None;
            }
            let insert_at = layers
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, l)| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
                .map(|(i, _)| i)
                .unwrap_or(layers.len());
            layers.insert(
                insert_at,
                StudioLayer {
                    name: device_name(id),
                    enabled: true,
                    opacity: 1.0,
                    effect: from,
                    mask: Mask::Devices { ids: vec![id.clone()] },
                },
            );
            Some(&mut layers[insert_at].effect)
        }
    }
}

pub fn drop_zone(config: &mut Config, target: &LightingTarget) {
    let Effect::Studio { layers } = &mut config.effect else { return };
    match target {
        LightingTarget::Desk => return,
        LightingTarget::Lights => {
            layers.retain(|l| !matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }));
        }
        LightingTarget::Device(id) => {
            for i in (1..layers.len()).rev() {
                if let Mask::Devices { ids } = &mut layers[i].mask {
                    ids.retain(|x| x != id);
                    if ids.is_empty() {
                        layers.remove(i);
                    }
                }
            }
        }
    }
    tidy_zones(config);
}

pub fn tidy_zones(config: &mut Config) {
    let collapse = matches!(
        &config.effect,
        Effect::Studio { layers } if layers.len() == 1 && layers[0].mask == Mask::All
    );
    if collapse {
        let taken = std::mem::take(&mut config.effect);
        if let Effect::Studio { mut layers } = taken {
            config.effect = layers.remove(0).effect;
        }
    }
}

pub fn ensure_studio(config: &mut Config) {
    if !matches!(config.effect, Effect::Studio { .. }) {
        let base = config.effect.clone();
        config.effect = Effect::Studio {
            layers: vec![StudioLayer {
                name: "Whole desk".into(),
                enabled: true,
                opacity: 1.0,
                effect: base,
                mask: Mask::All,
            }],
        };
    }
}

pub fn switch_effect_kind(effect: &mut Effect, kind: &str) {
    if kind_of(effect).as_deref() == Some(kind) {
        return;
    }
    if let Some(next) = default_effect(kind) {
        *effect = next;
    }
}

pub fn snap_desk(v: f32, fine: bool) -> f32 {
    let step = if fine { 20.0 } else { 4.0 };
    (v * step).round() / step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_round_trip_collapses_back_to_plain_effect() {
        let mut cfg = Config::default();
        assert!(is_zonable(&cfg));
        let target = LightingTarget::Device("razer-basilisk-v3-pro".into());
        *ensure_zone_mut(&mut cfg, &target, |_| "Basilisk V3 Pro".into()).unwrap() = Effect::Off;
        assert!(matches!(cfg.effect, Effect::Studio { .. }));
        assert!(has_custom_zone(&cfg, &target));
        assert_eq!(effect_for_target(&cfg, &target), Effect::Off);
        drop_zone(&mut cfg, &target);
        assert!(!matches!(cfg.effect, Effect::Studio { .. }));
    }

    #[test]
    fn paint_and_invert_lights_work() {
        let m = Mask::All;
        let m = paint_mask(&m, ("kb".into(), "W".into()), true);
        let m = paint_mask(&m, ("kb".into(), "A".into()), true);
        let m = paint_mask(&m, ("kb".into(), "W".into()), false);
        assert_eq!(lights_of_mask(&m), vec![("kb".into(), "A".into())]);
    }

    #[test]
    fn eight_modifiers_round_trip_and_capture_work() {
        use uncoil_core::features::keymap::Function;
        let ordered = order_modifiers(&["rwin", "lshift", "lctrl", "lshift", "ralt"]);
        assert_eq!(ordered, vec!["lctrl", "lshift", "ralt", "rwin"]);

        let standalone = format_key_spec(&["rshift".into()], None).unwrap();
        assert_eq!(standalone, "key +rshift");
        assert!(Function::parse_spec(&standalone).is_ok());

        let chord = format_key_spec(&["rctrl".into(), "lshift".into()], Some("print_screen")).unwrap();
        assert_eq!(chord, "key +lshift +rctrl PRINT_SCREEN");
        assert!(Function::parse_spec(&chord).is_ok());
        assert_eq!(format_key_spec(&[], None), None);

        let parsed = parse_key_mods_and_usage(&chord).unwrap();
        assert_eq!(parsed, (vec!["lshift".into(), "rctrl".into()], Some("PRINT_SCREEN".into())));

        let ks = gpui::Keystroke::parse("ctrl-shift-c").unwrap();
        assert_eq!(capture_gpui_keystroke(&ks), Some((vec!["lctrl".into(), "lshift".into()], "C".into())));
        assert_eq!(gpui_key_to_hid_usage("printscreen").as_deref(), Some("PRINT_SCREEN"));
        assert_eq!(gpui_key_to_hid_usage("menu").as_deref(), Some("APPLICATION"));

        let ms = format_macro_spec(4, 250, 1);
        assert_eq!(ms, "hold-macro 250");
        assert_eq!(parse_macro_spec(&ms), Some((250, 4, 1)));
        let macros = vec![MacroInfo { id: 250, name: "Copy".into(), size: 12 }];
        assert_eq!(action_name_with_macros(&ms, "", "kb", &macros), "Plays “Copy” while held");
    }
}
