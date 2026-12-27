//! Swatch Book design tokens, OS appearance resolution, reduced-motion detection,
//! Oklab color mixing, and monitor-aware window sizing.

use gpui::{Hsla, Rgba, WindowAppearance, rgba};
use std::sync::atomic::{AtomicU8, Ordering};
use uncoil_core::color::Rgb;

use crate::settings::Theme;

pub const RADIUS_SM: f32 = 5.0;
pub const RADIUS_MD: f32 = 8.0;
pub const RADIUS_LG: f32 = 10.0;

pub const TOP_BAR_H: f32 = 52.0;
pub const RAIL_W_WIDE: f32 = 208.0;
pub const RAIL_W_NARROW: f32 = 164.0;
pub const RAIL_BREAKPOINT: f32 = 1200.0;
pub const STACK_BREAKPOINT: f32 = 900.0;

/// Four named gel swatches from DESIGN.md. Every UI accent colour is either one of these
/// named gels (with its name next to it) or a device's real LED colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GelKind {
    Yours,
    Media,
    Light,
    System,
}

impl GelKind {
    pub const ALL: [GelKind; 4] = [GelKind::Yours, GelKind::Media, GelKind::Light, GelKind::System];

    pub fn label(self) -> &'static str {
        match self {
            GelKind::Yours => "Your change",
            GelKind::Media => "Media & macros",
            GelKind::Light => "Lighting",
            GelKind::System => "System",
        }
    }

    pub fn color(self, theme: &SwatchTheme) -> Hsla {
        match self {
            GelKind::Yours => theme.gel_yours,
            GelKind::Media => theme.gel_media,
            GelKind::Light => theme.gel_light,
            GelKind::System => theme.gel_system,
        }
    }
}

/// Complete Swatch Book palette for either Light or Dark mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwatchTheme {
    pub is_dark: bool,
    pub ground: Hsla,
    pub raised: Hsla,
    pub surface: Hsla,
    pub surface_2: Hsla,
    pub surface_3: Hsla,
    pub ink: Hsla,
    pub ink_2: Hsla,
    pub ink_3: Hsla,
    pub ink_4: Hsla,
    pub seam: Hsla,
    pub seam_2: Hsla,
    pub gel_yours: Hsla,
    pub gel_media: Hsla,
    pub gel_light: Hsla,
    pub gel_system: Hsla,
    pub changed: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub select: Hsla,
    // Device drawing surfaces (follow theme on edit screens)
    pub cap: Hsla,
    pub cap_edge: Hsla,
    pub cap_skirt: Hsla,
    pub case: Hsla,
    pub case_edge: Hsla,
    pub shell_top: Hsla,
    pub led_off: Hsla,
    pub seam_line: Hsla,
    pub plate: Hsla,
}

/// Devices on the lit desk always wear their real black finish in both light and dark themes
/// so LED colours read accurately.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceFinish {
    pub cap: Hsla,
    pub cap_edge: Hsla,
    pub cap_skirt: Hsla,
    pub case: Hsla,
    pub case_edge: Hsla,
    pub shell_top: Hsla,
    pub led_off: Hsla,
    pub seam_line: Hsla,
    pub plate: Hsla,
    pub cloth: Hsla,
    pub desk_select_outer: Hsla,
    pub desk_select_inner: Hsla,
}

fn hex(v: u32) -> Hsla {
    rgba((v << 8) | 0xFF).into()
}

fn hex_a(v: u32, a: u8) -> Hsla {
    rgba((v << 8) | u32::from(a)).into()
}

impl SwatchTheme {
    pub fn light() -> Self {
        Self {
            is_dark: false,
            ground: hex(0xF7F6F3),
            raised: hex(0xF1EFEB),
            surface: hex(0xFFFFFF),
            surface_2: hex(0xEBE8E3),
            surface_3: hex(0xE2DED7),
            ink: hex(0x1F1D1A),
            ink_2: hex(0x514C45),
            ink_3: hex(0x615B53),
            ink_4: hex(0xA39D94),
            seam: hex(0xE3E0DA),
            seam_2: hex(0xCFCAC2),
            gel_yours: hex(0x2F8A4C),
            gel_media: hex(0xB97A12),
            gel_light: hex(0xB13A80),
            gel_system: hex(0x3A63C4),
            changed: hex(0x1F1D1A),
            ok: hex(0x1F8F3F),
            warn: hex(0x9A4607),
            select: hex(0x1F1D1A),
            cap: hex(0xFFFFFF),
            cap_edge: hex_a(0x1F1D1A, 31),
            cap_skirt: hex(0xE7E3DC),
            case: hex(0xE9E6E0),
            case_edge: hex_a(0x1F1D1A, 51),
            shell_top: hex(0xF2EFEA),
            led_off: hex(0xD6D1C9),
            seam_line: hex_a(0x1F1D1A, 71),
            plate: hex(0xDCD8D0),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            ground: hex(0x161514),
            raised: hex(0x1B1A18),
            surface: hex(0x22201E),
            surface_2: hex(0x2B2825),
            surface_3: hex(0x34302C),
            ink: hex(0xEEEAE4),
            ink_2: hex(0xC2BBB1),
            ink_3: hex(0xA69F95),
            ink_4: hex(0x615B54),
            seam: hex(0x2E2B28),
            seam_2: hex(0x45413C),
            gel_yours: hex(0x58B06C),
            gel_media: hex(0xE0A33E),
            gel_light: hex(0xCF5AA0),
            gel_system: hex(0x5B84E0),
            changed: hex(0xEEEAE4),
            ok: hex(0x4AB075),
            warn: hex(0xE3B341),
            select: hex(0xEEEAE4),
            cap: hex(0x2C2926),
            cap_edge: hex_a(0x000000, 89),
            cap_skirt: hex(0x211F1C),
            case: hex(0x1E1C1A),
            case_edge: hex_a(0x000000, 140),
            shell_top: hex(0x25221F),
            led_off: hex(0x3A3632),
            seam_line: hex_a(0xFFFFFF, 41),
            plate: hex(0x151412),
        }
    }

    pub fn resolve(override_theme: Theme, appearance: WindowAppearance) -> Self {
        match override_theme {
            Theme::Light => Self::light(),
            Theme::Dark => Self::dark(),
            Theme::System => match appearance {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
                WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            },
        }
    }

    pub fn transparent() -> Hsla {
        rgba(0x00000000).into()
    }
}

impl DeviceFinish {
    pub fn constant() -> Self {
        Self {
            cap: hex(0x34302C),
            cap_edge: hex_a(0x000000, 128),
            cap_skirt: hex(0x1B1917),
            case: hex(0x0F0E0D),
            case_edge: hex_a(0xFFFFFF, 33),
            shell_top: hex(0x1F1D1B),
            led_off: hex(0x2C2926),
            seam_line: hex_a(0xFFFFFF, 43),
            plate: hex(0x090808),
            cloth: hex(0x1D1C1A),
            desk_select_outer: hex(0xEEEAE4),
            desk_select_inner: hex(0x161514),
        }
    }
}

pub fn rgb_to_hsla(c: Rgb) -> Hsla {
    Rgba { r: f32::from(c.0) / 255.0, g: f32::from(c.1) / 255.0, b: f32::from(c.2) / 255.0, a: 1.0 }.into()
}

/// Convert a `#rrggbb` hex string (with or without leading `#`) into `Rgb`.
pub fn parse_hex_rgb(s: &str) -> Option<Rgb> {
    let hex = s.trim().strip_prefix('#').unwrap_or_else(|| s.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Rgb(r, g, b))
}

/// Preserve exact LED colour when lit; give dark/off swatch cells a warm graphite cap floor.
pub fn cap_fill_for_swatch(c: Rgb) -> Hsla {
    let lum = f32::from(c.0.max(c.1).max(c.2)) / 255.0;
    let floor = (1.0 - lum * 4.0).max(0.0);
    let r = (f32::from(c.0) + 30.0 * floor).round().clamp(0.0, 255.0) as u8;
    let g = (f32::from(c.1) + 28.0 * floor).round().clamp(0.0, 255.0) as u8;
    let b = (f32::from(c.2) + 26.0 * floor).round().clamp(0.0, 255.0) as u8;
    rgb_to_hsla(Rgb(r, g, b))
}

/// Returns a darkened lit keycap skirt using Oklab mixing toward `#0e0d0c`.
pub fn lit_cap_skirt(top: Hsla) -> Hsla {
    oklab_mix(top, hex(0x0E0D0C), 0.36)
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn linear_rgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let l = 0.41222146 * r + 0.53633255 * g + 0.051445995 * b;
    let m = 0.2119035 * r + 0.6806995 * g + 0.10739696 * b;
    let s = 0.08830246 * r + 0.28171885 * g + 0.6299787 * b;
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    (
        0.21045426 * l_ + 0.7936178 * m_ - 0.004072047 * s_,
        1.9779985 * l_ - 2.4285922 * m_ + 0.4505937 * s_,
        0.025904037 * l_ + 0.78277177 * m_ - 0.80867577 * s_,
    )
}

fn oklab_to_linear_rgb(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let l_ = l + 0.39633778 * a + 0.21580376 * b;
    let m_ = l - 0.105561346 * a - 0.06385417 * b;
    let s_ = l - 0.08948418 * a - 1.2914855 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    (
        4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
        -1.268438 * l + 2.6097574 * m - 0.34131938 * s,
        -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s,
    )
}

/// Perceptually uniform Oklab interpolation between two colours (`t` clamped to `0..=1`).
pub fn oklab_mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ra: Rgba = a.into();
    let rb: Rgba = b.into();
    let la = linear_rgb_to_oklab(srgb_to_linear(ra.r), srgb_to_linear(ra.g), srgb_to_linear(ra.b));
    let lb = linear_rgb_to_oklab(srgb_to_linear(rb.r), srgb_to_linear(rb.g), srgb_to_linear(rb.b));
    let (lr, lg, lb_ch) =
        oklab_to_linear_rgb(la.0 + (lb.0 - la.0) * t, la.1 + (lb.1 - la.1) * t, la.2 + (lb.2 - la.2) * t);
    Rgba { r: linear_to_srgb(lr), g: linear_to_srgb(lg), b: linear_to_srgb(lb_ch), a: ra.a + (rb.a - ra.a) * t }.into()
}

/// Read the OS "reduce motion" accessibility setting.
pub fn os_reduced_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        workspace.accessibilityDisplayShouldReduceMotion()
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut enabled: i32 = 1;
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut enabled as *mut i32).cast(), 0) };
        ok != 0 && enabled == 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// 0 = read OS setting, 1 = force false, 2 = force true (for deterministic tests).
static REDUCED_MOTION_OVERRIDE: AtomicU8 = AtomicU8::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionPolicy {
    pub reduced: bool,
}

impl MotionPolicy {
    pub fn from_system() -> Self {
        let reduced = match REDUCED_MOTION_OVERRIDE.load(Ordering::Relaxed) {
            1 => false,
            2 => true,
            _ => os_reduced_motion(),
        };
        Self { reduced }
    }

    pub fn set_test_override(value: Option<bool>) {
        REDUCED_MOTION_OVERRIDE.store(
            match value {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
            Ordering::Relaxed,
        );
    }

    pub fn duration_ms(self, ms: u64) -> u64 {
        if self.reduced { 0 } else { ms }
    }
}

/// Target logical window size for a monitor of `(screen_w, screen_h)` logical pixels:
/// 1280×800 on 1080p, 1440×900 on 1440p, clamped 1024×680..1600×1000, leaving 48 px taskbar/menu room.
pub fn window_size_for_screen(screen_w: f64, screen_h: f64) -> (f64, f64) {
    let width = (screen_w * 0.5625).max(1280.0).clamp(1024.0, 1600.0).min(screen_w);
    let max_h = (screen_h - 48.0).max(680.0).min(screen_h);
    let height = (screen_h * 0.625).max(800.0).clamp(680.0, 1000.0).min(max_h);
    (width.round(), height.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_size_fits_common_monitors() {
        assert_eq!(window_size_for_screen(1920.0, 1080.0), (1280.0, 800.0));
        assert_eq!(window_size_for_screen(2560.0, 1440.0), (1440.0, 900.0));
        assert_eq!(window_size_for_screen(1440.0, 900.0), (1280.0, 800.0));
        assert_eq!(window_size_for_screen(1024.0, 720.0), (1024.0, 680.0));
        assert_eq!(window_size_for_screen(3840.0, 2160.0), (1600.0, 1000.0));
    }

    #[test]
    fn theme_resolution_matches_swatch_book_tokens() {
        let light = SwatchTheme::resolve(Theme::System, WindowAppearance::Light);
        let dark = SwatchTheme::resolve(Theme::System, WindowAppearance::Dark);
        assert!(!light.is_dark);
        assert!(dark.is_dark);
        assert_eq!(SwatchTheme::resolve(Theme::Dark, WindowAppearance::Light), dark);
        assert_eq!(SwatchTheme::resolve(Theme::Light, WindowAppearance::Dark), light);
        assert_eq!(SwatchTheme::resolve(Theme::System, WindowAppearance::VibrantDark), dark);
        assert_eq!(SwatchTheme::resolve(Theme::System, WindowAppearance::VibrantLight), light);
        let light_ground: Rgba = light.ground.into();
        assert!((light_ground.r - 0xF7 as f32 / 255.0).abs() < 0.01);
        let dark_ground: Rgba = dark.ground.into();
        assert!((dark_ground.r - 0x16 as f32 / 255.0).abs() < 0.01);
        let finish = DeviceFinish::constant();
        let finish_case: Rgba = finish.case.into();
        assert!((finish_case.r - 0x0F as f32 / 255.0).abs() < 0.01);
    }

    #[test]
    fn oklab_mix_interpolates_endpoints_and_midpoint() {
        let a = rgb_to_hsla(Rgb(255, 0, 0));
        let b = rgb_to_hsla(Rgb(0, 0, 255));
        let start: Rgba = oklab_mix(a, b, 0.0).into();
        let end: Rgba = oklab_mix(a, b, 1.0).into();
        let mid: Rgba = oklab_mix(a, b, 0.5).into();
        assert!((start.r - 1.0).abs() < 0.01 && start.b < 0.01);
        assert!((end.b - 1.0).abs() < 0.01 && end.r < 0.01);
        assert!(mid.r > 0.2 && mid.b > 0.2);
    }

    #[test]
    fn motion_policy_zeros_durations_when_reduced() {
        assert_eq!(MotionPolicy { reduced: false }.duration_ms(220), 220);
        assert_eq!(MotionPolicy { reduced: true }.duration_ms(220), 0);
        MotionPolicy::set_test_override(Some(true));
        assert!(MotionPolicy::from_system().reduced);
        MotionPolicy::set_test_override(Some(false));
        assert!(!MotionPolicy::from_system().reduced);
        MotionPolicy::set_test_override(None);
    }

    #[test]
    fn parse_hex_rgb_handles_valid_and_invalid() {
        assert_eq!(parse_hex_rgb("#e0a33e"), Some(Rgb(224, 163, 62)));
        assert_eq!(parse_hex_rgb("2f8a4c"), Some(Rgb(47, 138, 76)));
        assert_eq!(parse_hex_rgb("#123"), None);
        assert_eq!(parse_hex_rgb("zzzzzz"), None);
    }
}
