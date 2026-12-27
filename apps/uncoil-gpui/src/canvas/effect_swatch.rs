//! 15×5 mini keyboard effect swatch rendered directly via `uncoil_core::effect::Effect`.
//! Deterministic still when inactive, paused, or under reduced motion; live when active.

use gpui::{Bounds, Div, Pixels, Styled, Window, canvas, div, fill, point, prelude::*, px, rgba, size};
use uncoil_core::color::Rgb;
use uncoil_core::effect::{Bounds as EffectBounds, Effect, Inputs, MeterBackground, MeterOrigin, MeterPalette, Press};

use crate::theme::{DeviceFinish, cap_fill_for_swatch, rgb_to_hsla};

const COLS: usize = 15;
const ROWS: usize = 5;
const KB_W: f32 = 16.25;
const KB_H: f32 = 6.25;
pub const SWATCH_STILL_T: f32 = 4.0;

const REACTIVE_SAMPLES: &[(usize, usize, f32)] =
    &[(2, 1, 0.06), (5, 3, 0.24), (8, 2, 0.03), (10, 1, 0.48), (12, 3, 0.16), (4, 0, 0.62), (13, 2, 0.36)];

fn cell_pos(c: usize, r: usize) -> (f32, f32) {
    (((c as f32 + 0.5) / COLS as f32) * KB_W, ((r as f32 + 0.5) / ROWS as f32) * KB_H)
}

fn base_inputs() -> Inputs<'static> {
    Inputs {
        bounds: Some(EffectBounds { min_x: 0.0, min_y: 0.0, max_x: KB_W, max_y: KB_H }),
        keyboard_center: Some((KB_W * 0.5, KB_H * 0.5)),
        ..Inputs::default()
    }
}

/// Evaluate the 15×5 swatch colours (row-major) for either deterministic still or live time `t`.
pub fn evaluate_swatch_grid(effect: &Effect, live_t: Option<f32>) -> Vec<uncoil_core::color::Rgb> {
    let mut out = Vec::with_capacity(ROWS * COLS);
    let base = base_inputs();

    if let Some(t) = live_t {
        let mut presses = Vec::new();
        if matches!(effect, Effect::Reactive { .. } | Effect::Ripple { .. }) {
            let cycle = (t * 1.4).floor() as usize;
            for i in 0..3 {
                let idx = (cycle + i * 2) % REACTIVE_SAMPLES.len();
                let (c, r, _) = REACTIVE_SAMPLES[idx];
                let (x, y) = cell_pos(c, r);
                let age = ((t * 1.4).fract() + i as f32 * 0.33).min(1.4);
                presses.push(Press { x, y, t: t - age });
            }
        }
        let audio = (0.5 + 0.3 * (t * 2.3).sin() + 0.15 * (t * 7.1).sin()).clamp(0.0, 1.0);
        let inputs = Inputs { presses: &presses, audio, ..base };
        let frame = effect.at_with(t, 1.0, 1.0, &inputs);
        for r in 0..ROWS {
            for c in 0..COLS {
                let (x, y) = cell_pos(c, r);
                out.push(frame.color_led("", "", x, y));
            }
        }
        return out;
    }

    // Deterministic still frames matching EffectSwatch.svelte
    match effect {
        Effect::Spectrum { period_s } => {
            let period = period_s.max(0.5);
            for r in 0..ROWS {
                let frame = effect.at_with((r as f32 / ROWS as f32) * period, 1.0, 1.0, &base);
                let (x, y) = cell_pos(0, r);
                let color = frame.color_led("", "", x, y);
                for _ in 0..COLS {
                    out.push(color);
                }
            }
            return out;
        }
        Effect::Breathing { colors, period_s } => {
            let period = period_s.max(0.5);
            let cycles = if colors.is_empty() {
                3.0
            } else if colors.len() == 1 {
                1.0
            } else {
                2.0
            };
            let mut cols = Vec::with_capacity(COLS);
            for c in 0..COLS {
                let tc = ((c as f32 + 0.5) / COLS as f32) * period * cycles;
                let frame = effect.at_with(tc, 1.0, 1.0, &base);
                let (x, y) = cell_pos(c, 0);
                cols.push(frame.color_led("", "", x, y));
            }
            for _ in 0..ROWS {
                out.extend_from_slice(&cols);
            }
            return out;
        }
        Effect::Reactive { fade_s, .. } => {
            let fade = fade_s.max(0.05);
            let t = SWATCH_STILL_T;
            let presses: Vec<Press> = REACTIVE_SAMPLES
                .iter()
                .map(|&(c, r, frac)| {
                    let (x, y) = cell_pos(c, r);
                    Press { x, y, t: t - frac * fade }
                })
                .collect();
            let inputs = Inputs { presses: &presses, ..base };
            let frame = effect.at_with(t, 1.0, 1.0, &inputs);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let (x, y) = cell_pos(c, r);
                    out.push(frame.color_led("", "", x, y));
                }
            }
            return out;
        }
        Effect::Ripple { speed, fade_s, .. } => {
            let fade = fade_s.max(0.05);
            let speed = speed.max(0.5);
            let t = SWATCH_STILL_T;
            let (x1, y1) = cell_pos(5, 2);
            let (x2, y2) = cell_pos(11, 3);
            let presses = vec![
                Press { x: x1, y: y1, t: t - (fade * 0.42).min(3.1 / speed) },
                Press { x: x2, y: y2, t: t - (fade * 0.25).min(1.8 / speed) },
            ];
            let inputs = Inputs { presses: &presses, ..base };
            let frame = effect.at_with(t, 1.0, 1.0, &inputs);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let (x, y) = cell_pos(c, r);
                    out.push(frame.color_led("", "", x, y));
                }
            }
            return out;
        }
        Effect::AudioMeter { .. } => {
            let inputs = Inputs { audio: 0.72, ..base };
            let frame = effect.at_with(SWATCH_STILL_T, 1.0, 1.0, &inputs);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let (x, y) = cell_pos(c, r);
                    out.push(frame.color_led("", "", x, y));
                }
            }
            return out;
        }
        Effect::Static { .. } | Effect::Off => {
            let frame = effect.at_with(0.0, 1.0, 1.0, &base);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let (x, y) = cell_pos(c, r);
                    out.push(frame.color_led("", "", x, y));
                }
            }
            return out;
        }
        _ => {}
    }

    let frame = effect.at_with(SWATCH_STILL_T, 1.0, 1.0, &base);
    for r in 0..ROWS {
        for c in 0..COLS {
            let (x, y) = cell_pos(c, r);
            out.push(frame.color_led("", "", x, y));
        }
    }
    out
}

const MINI_COLS: usize = 17;
const MINI_ROWS: usize = 12;

const RAINBOW_STOPS: &[(f32, Rgb)] = &[
    (0.0 / 7.0, Rgb(0xFF, 0x00, 0x00)),
    (1.0 / 7.0, Rgb(0xFF, 0x8A, 0x00)),
    (2.0 / 7.0, Rgb(0xFF, 0xE6, 0x00)),
    (3.0 / 7.0, Rgb(0x2B, 0xD9, 0x4A)),
    (4.0 / 7.0, Rgb(0x00, 0xB3, 0xFF)),
    (5.0 / 7.0, Rgb(0x3A, 0x3A, 0xFF)),
    (6.0 / 7.0, Rgb(0xB0, 0x40, 0xFF)),
    (1.0, Rgb(0xFF, 0x00, 0x60)),
];

const WHEEL_STOPS: &[(f32, Rgb)] = &[
    (0.0 / 8.0, Rgb(0xFF, 0x00, 0x00)),
    (1.0 / 8.0, Rgb(0xFF, 0x8A, 0x00)),
    (2.0 / 8.0, Rgb(0xFF, 0xE6, 0x00)),
    (3.0 / 8.0, Rgb(0x2B, 0xD9, 0x4A)),
    (4.0 / 8.0, Rgb(0x00, 0xB3, 0xFF)),
    (5.0 / 8.0, Rgb(0x3A, 0x3A, 0xFF)),
    (6.0 / 8.0, Rgb(0xB0, 0x40, 0xFF)),
    (7.0 / 8.0, Rgb(0xFF, 0x00, 0x60)),
    (1.0, Rgb(0xFF, 0x00, 0x00)),
];

const FIRE_STOPS: &[(f32, Rgb)] = &[
    (0.00, Rgb(0xFF, 0xD3, 0x4D)),
    (0.28, Rgb(0xFF, 0x8A, 0x00)),
    (0.55, Rgb(0xD7, 0x26, 0x2E)),
    (0.85, Rgb(0x3A, 0x0A, 0x06)),
    (1.00, Rgb(0x12, 0x06, 0x04)),
];

const STAR_DOTS: &[(Rgb, f32, f32)] = &[
    (Rgb(0xFF, 0xF4, 0xC0), 0.22, 0.30),
    (Rgb(0x77, 0xAA, 0xDD), 0.64, 0.22),
    (Rgb(0xFF, 0x88, 0xAA), 0.40, 0.70),
    (Rgb(0xFF, 0xFF, 0xEE), 0.82, 0.60),
    (Rgb(0xAA, 0xDD, 0xFF), 0.12, 0.76),
    (Rgb(0xFF, 0xDD, 0x77), 0.56, 0.46),
];

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

fn sample_stops(t: f32, stops: &[(f32, Rgb)]) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let Some(&(first_t, first_c)) = stops.first() else { return Rgb(0, 0, 0) };
    if t <= first_t {
        return first_c;
    }
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let local = ((t - t0) / (t1 - t0).max(1e-5)).clamp(0.0, 1.0);
            return lerp_rgb(c0, c1, local);
        }
    }
    stops.last().map(|&(_, c)| c).unwrap_or(first_c)
}

fn linear_t(u: f32, v: f32, angle_deg: f32) -> f32 {
    let rad = angle_deg.to_radians();
    let dx = rad.sin();
    let dy = -rad.cos();
    let denom = (dx.abs() + dy.abs()).max(1e-5);
    (0.5 + ((u - 0.5) * dx + (v - 0.5) * dy) / denom).clamp(0.0, 1.0)
}

/// Colour at normalised `(u, v)` (`0..=1`) for the compact CSS-equivalent layer/effect swatch,
/// matching `swatchFor` in `apps/uncoil/src/lib/effects.ts`.
pub fn mini_swatch_color_at(effect: &Effect, u: f32, v: f32) -> Rgb {
    let u = u.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    match effect {
        Effect::Static { color } => *color,
        Effect::Off => Rgb(0x0F, 0x0E, 0x0D),
        Effect::Wave { angle_deg, .. } => sample_stops(linear_t(u, v, 90.0 + angle_deg), RAINBOW_STOPS),
        Effect::Spectrum { .. } => {
            if v < 0.16 {
                Rgb(0xFF, 0x00, 0x60)
            } else if v < 0.33 {
                Rgb(0xFF, 0x8A, 0x00)
            } else if v < 0.50 {
                Rgb(0xFF, 0xE6, 0x00)
            } else if v < 0.66 {
                Rgb(0x2B, 0xD9, 0x4A)
            } else if v < 0.83 {
                Rgb(0x00, 0xB3, 0xFF)
            } else {
                Rgb(0xB0, 0x40, 0xFF)
            }
        }
        Effect::Breathing { colors, .. } => {
            let a = colors.first().copied().unwrap_or(Rgb(0xFF, 0x40, 0x60));
            let b = colors.get(1).copied().or_else(|| colors.first().copied()).unwrap_or(Rgb(0x40, 0xA0, 0xFF));
            let dark = Rgb(0x11, 0x11, 0x11);
            sample_stops(u, &[(0.0, dark), (0.25, a), (0.5, dark), (0.75, b), (1.0, dark)])
        }
        Effect::Starlight { colors, .. } => {
            let mut acc = Rgb(0x12, 0x12, 0x12);
            for (i, &(default_c, sx, sy)) in STAR_DOTS.iter().enumerate() {
                let d = ((u - sx) * 34.0).hypot((v - sy) * 24.0);
                if d < 4.2 {
                    let dot_c = if colors.is_empty() { default_c } else { colors[i % colors.len()] };
                    let alpha = if d <= 3.0 { 1.0 } else { (4.2 - d) / 1.2 };
                    acc = lerp_rgb(acc, dot_c, alpha);
                }
            }
            acc
        }
        Effect::Fire { .. } => sample_stops(1.0 - v, FIRE_STOPS),
        Effect::Wheel { .. } => {
            let t = (u - 0.5).atan2(-(v - 0.5)).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
            sample_stops(t, WHEEL_STOPS)
        }
        Effect::Reactive { color, .. } => {
            let c = color.unwrap_or(Rgb(0x7A, 0xD3, 0xFF));
            let mut acc = Rgb(0x14, 0x14, 0x14);
            let d2 = ((u - 0.30) * 34.0).hypot((v - 0.40) * 24.0);
            if d2 < 8.0 {
                let a = (if d2 <= 6.5 { 1.0 } else { (8.0 - d2) / 1.5 }) * (0x88 as f32 / 255.0);
                acc = lerp_rgb(acc, c, a);
            }
            let d1 = ((u - 0.62) * 34.0).hypot((v - 0.50) * 24.0);
            if d1 < 11.0 {
                let a = if d1 <= 9.5 { 1.0 } else { (11.0 - d1) / 1.5 };
                acc = lerp_rgb(acc, c, a);
            }
            acc
        }
        Effect::Ripple { color, .. } => {
            let c = color.unwrap_or(Rgb(0x7A, 0xD3, 0xFF));
            let base = Rgb(0x14, 0x14, 0x14);
            let d = ((u - 0.50) * 34.0).hypot((v - 0.55) * 24.0);
            let r = d.rem_euclid(14.0);
            if r <= 2.4 {
                c
            } else if r < 3.6 {
                lerp_rgb(c, base, (r - 2.4) / 1.2)
            } else {
                base
            }
        }
        Effect::AudioMeter { origin, palette, color, background, background_color, .. } => {
            let c = color.unwrap_or(Rgb(224, 163, 62));
            let bg = if *background == MeterBackground::Color {
                background_color.unwrap_or(Rgb(38, 198, 218))
            } else {
                Rgb(0x1A, 0x1A, 0x1A)
            };
            match origin {
                MeterOrigin::Center => {
                    if !(0.15..=0.85).contains(&u) {
                        return bg;
                    }
                    match palette {
                        MeterPalette::Single => c,
                        MeterPalette::Rainbow => sample_stops(
                            u,
                            &[
                                (0.15, Rgb(0xFF, 0x00, 0x60)),
                                (0.28, Rgb(0xFF, 0x8A, 0x00)),
                                (0.38, Rgb(0xFF, 0xE6, 0x00)),
                                (0.50, Rgb(0x2B, 0xD9, 0x4A)),
                                (0.62, Rgb(0xFF, 0xE6, 0x00)),
                                (0.72, Rgb(0xFF, 0x8A, 0x00)),
                                (0.85, Rgb(0xFF, 0x00, 0x60)),
                            ],
                        ),
                        MeterPalette::Meter => sample_stops(
                            u,
                            &[
                                (0.15, Rgb(0xFF, 0x3B, 0x2F)),
                                (0.30, Rgb(0xFF, 0xE6, 0x00)),
                                (0.50, Rgb(0x2B, 0xD9, 0x4A)),
                                (0.70, Rgb(0xFF, 0xE6, 0x00)),
                                (0.85, Rgb(0xFF, 0x3B, 0x2F)),
                            ],
                        ),
                    }
                }
                MeterOrigin::Left => {
                    if u > 0.70 {
                        return bg;
                    }
                    match palette {
                        MeterPalette::Single => c,
                        MeterPalette::Rainbow => sample_stops(
                            u,
                            &[
                                (0.00, Rgb(0xFF, 0x00, 0x00)),
                                (0.20, Rgb(0xFF, 0x8A, 0x00)),
                                (0.38, Rgb(0xFF, 0xE6, 0x00)),
                                (0.55, Rgb(0x2B, 0xD9, 0x4A)),
                                (0.70, Rgb(0x00, 0xB3, 0xFF)),
                            ],
                        ),
                        MeterPalette::Meter => sample_stops(
                            u,
                            &[
                                (0.00, Rgb(0x2B, 0xD9, 0x4A)),
                                (0.45, Rgb(0xFF, 0xE6, 0x00)),
                                (0.70, Rgb(0xFF, 0x3B, 0x2F)),
                            ],
                        ),
                    }
                }
            }
        }
        Effect::Studio { layers } => layers
            .iter()
            .rev()
            .find(|l| l.enabled)
            .map(|l| mini_swatch_color_at(&l.effect, u, v))
            .unwrap_or(Rgb(0x0F, 0x0E, 0x0D)),
    }
}

/// Compact mini swatch matching `.mini` in `StudioView.svelte` (`34×24` for layer rows/picker,
/// `16×12` for right-panel effect chips). Uses fast-path solid fills for `Static` and `Off`,
/// and a crisp `17×12` canvas grid for gradients/patterns.
pub fn mini_effect_swatch(effect: Effect, width: f32, height: f32) -> Div {
    let base = div()
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .rounded(px(4.0))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0x0000001F));
    match effect {
        Effect::Static { color } => base.bg(rgb_to_hsla(color)),
        Effect::Off => base.bg(DeviceFinish::constant().case),
        other => base.child(
            canvas(
                move |_bounds: Bounds<Pixels>, _w, _cx| {
                    let mut grid = Vec::with_capacity(MINI_COLS * MINI_ROWS);
                    for r in 0..MINI_ROWS {
                        let v = (r as f32 + 0.5) / MINI_ROWS as f32;
                        for c in 0..MINI_COLS {
                            let u = (c as f32 + 0.5) / MINI_COLS as f32;
                            grid.push(mini_swatch_color_at(&other, u, v));
                        }
                    }
                    grid
                },
                move |bounds: Bounds<Pixels>, grid, window: &mut Window, _cx| {
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    if w <= 0.5 || h <= 0.5 {
                        return;
                    }
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let cw = w / MINI_COLS as f32;
                    let ch = h / MINI_ROWS as f32;
                    for r in 0..MINI_ROWS {
                        for c in 0..MINI_COLS {
                            let color = grid.get(r * MINI_COLS + c).copied().unwrap_or(Rgb(0, 0, 0));
                            let x0 = ox + c as f32 * cw;
                            let y0 = oy + r as f32 * ch;
                            let rect = Bounds { origin: point(px(x0), px(y0)), size: size(px(cw + 0.5), px(ch + 0.5)) };
                            window.paint_quad(fill(rect, rgb_to_hsla(color)));
                        }
                    }
                },
            )
            .size_full(),
        ),
    }
}

/// Render a 15×5 mini keyboard swatch element inside GPUI.
pub fn effect_swatch_canvas(
    effect: Effect,
    active: bool,
    paused: bool,
    reduced_motion: bool,
    t: f32,
) -> gpui::Canvas<Vec<uncoil_core::color::Rgb>> {
    let live_t = if active && !paused && !reduced_motion { Some(t) } else { None };
    canvas(
        move |_bounds: Bounds<Pixels>, _window: &mut Window, _cx| evaluate_swatch_grid(&effect, live_t),
        move |bounds: Bounds<Pixels>, colors, window: &mut Window, _cx| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 1.0 || h <= 1.0 {
                return;
            }
            window.paint_quad(fill(bounds, rgba(0x100F0EFF)).corner_radii(px(5.0)));
            let gap = 1.5f32;
            let kw = ((w - gap * (COLS as f32 + 1.0)) / COLS as f32).max(1.0);
            let kh = ((h - gap * (ROWS as f32 + 1.0)) / ROWS as f32).max(1.0);
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            for r in 0..ROWS {
                for c in 0..COLS {
                    let color = colors.get(r * COLS + c).copied().unwrap_or(uncoil_core::color::Rgb(0, 0, 0));
                    let rect = Bounds {
                        origin: point(px(ox + gap + c as f32 * (kw + gap)), px(oy + gap + r as f32 * (kh + gap))),
                        size: size(px(kw), px(kh)),
                    };
                    window.paint_quad(fill(rect, cap_fill_for_swatch(color)).corner_radii(px(1.5)));
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use uncoil_core::color::Rgb;

    #[test]
    fn swatch_grid_is_deterministic_still_and_matches_dimensions() {
        let wave = Effect::Wave { angle_deg: 35.0, period_s: 14.0, wavelength: 26.0, reverse: false };
        let g1 = evaluate_swatch_grid(&wave, None);
        let g2 = evaluate_swatch_grid(&wave, None);
        assert_eq!(g1.len(), ROWS * COLS);
        assert_eq!(g1, g2);
        let off = evaluate_swatch_grid(&Effect::Off, None);
        assert!(off.iter().all(|&c| c == Rgb(0, 0, 0)));
        let st = evaluate_swatch_grid(&Effect::Static { color: Rgb(10, 200, 30) }, None);
        assert!(st.iter().all(|&c| c == Rgb(10, 200, 30)));
        let audio = evaluate_swatch_grid(
            &Effect::AudioMeter {
                sensitivity: 1.0,
                origin: uncoil_core::effect::MeterOrigin::Left,
                palette: uncoil_core::effect::MeterPalette::Meter,
                color: None,
                background: uncoil_core::effect::MeterBackground::Off,
                background_color: None,
            },
            None,
        );
        assert!(audio.iter().any(|&c| c != Rgb(0, 0, 0)));
    }

    #[test]
    fn mini_swatch_color_at_covers_all_11_effects() {
        assert_eq!(mini_swatch_color_at(&Effect::Static { color: Rgb(12, 34, 56) }, 0.5, 0.5), Rgb(12, 34, 56));
        assert_eq!(mini_swatch_color_at(&Effect::Off, 0.5, 0.5), Rgb(0x0F, 0x0E, 0x0D));

        // Wave varies across u for default angle 35 deg.
        let wave = Effect::Wave { angle_deg: 35.0, period_s: 14.0, wavelength: 26.0, reverse: false };
        assert_ne!(mini_swatch_color_at(&wave, 0.1, 0.5), mini_swatch_color_at(&wave, 0.9, 0.5));

        // Spectrum has distinct top and bottom vertical bands.
        let spec = Effect::Spectrum { period_s: 14.0 };
        assert_eq!(mini_swatch_color_at(&spec, 0.5, 0.05), Rgb(0xFF, 0x00, 0x60));
        assert_eq!(mini_swatch_color_at(&spec, 0.5, 0.95), Rgb(0xB0, 0x40, 0xFF));

        // Breathing uses colors[0] at 25% and colors[1] at 75%.
        let breath = Effect::Breathing { colors: vec![Rgb(200, 10, 20), Rgb(10, 20, 220)], period_s: 6.0 };
        assert_eq!(mini_swatch_color_at(&breath, 0.25, 0.5), Rgb(200, 10, 20));
        assert_eq!(mini_swatch_color_at(&breath, 0.75, 0.5), Rgb(10, 20, 220));
        assert_eq!(mini_swatch_color_at(&breath, 0.0, 0.5), Rgb(0x11, 0x11, 0x11));

        // Starlight lights a dot near (0.22, 0.30) and stays dark in corners.
        let star = Effect::Starlight { colors: vec![Rgb(255, 100, 0)], density: 0.15, twinkle_s: 1.6 };
        assert_eq!(mini_swatch_color_at(&star, 0.22, 0.30), Rgb(255, 100, 0));
        assert_eq!(mini_swatch_color_at(&star, 0.98, 0.98), Rgb(0x12, 0x12, 0x12));

        // Fire is warm bright at the bottom and dark at the top.
        let fire = Effect::Fire { speed: 1.0, height: 0.6 };
        assert_eq!(mini_swatch_color_at(&fire, 0.5, 1.0), Rgb(0xFF, 0xD3, 0x4D));
        assert_eq!(mini_swatch_color_at(&fire, 0.5, 0.0), Rgb(0x12, 0x06, 0x04));

        // Wheel varies around the center.
        let wheel = Effect::Wheel { period_s: 6.0, reverse: false, center: None };
        assert_ne!(mini_swatch_color_at(&wheel, 0.5, 0.1), mini_swatch_color_at(&wheel, 0.9, 0.5));

        // Reactive glows at (0.62, 0.50) and stays dark in corner.
        let react = Effect::Reactive { color: Some(Rgb(10, 220, 180)), fade_s: 1.0 };
        assert_eq!(mini_swatch_color_at(&react, 0.62, 0.50), Rgb(10, 220, 180));
        assert_eq!(mini_swatch_color_at(&react, 0.02, 0.95), Rgb(0x14, 0x14, 0x14));

        // Ripple is lit at center (0.50, 0.55) and dark in the unlit ring gap.
        let ripple = Effect::Ripple { color: Some(Rgb(200, 80, 255)), speed: 14.0, width: 2.0, fade_s: 1.5 };
        assert_eq!(mini_swatch_color_at(&ripple, 0.50, 0.55), Rgb(200, 80, 255));
        assert_eq!(mini_swatch_color_at(&ripple, 0.50 + 8.0 / 34.0, 0.55), Rgb(0x14, 0x14, 0x14));

        // AudioMeter left vs center, single palette, and color background.
        let am_left = Effect::AudioMeter {
            sensitivity: 1.0,
            origin: MeterOrigin::Left,
            palette: MeterPalette::Meter,
            color: None,
            background: MeterBackground::Transparent,
            background_color: None,
        };
        assert_eq!(mini_swatch_color_at(&am_left, 0.0, 0.5), Rgb(0x2B, 0xD9, 0x4A));
        assert_eq!(mini_swatch_color_at(&am_left, 0.85, 0.5), Rgb(0x1A, 0x1A, 0x1A));

        let am_center = Effect::AudioMeter {
            sensitivity: 1.0,
            origin: MeterOrigin::Center,
            palette: MeterPalette::Single,
            color: Some(Rgb(50, 150, 250)),
            background: MeterBackground::Color,
            background_color: Some(Rgb(20, 30, 40)),
        };
        assert_eq!(mini_swatch_color_at(&am_center, 0.05, 0.5), Rgb(20, 30, 40));
        assert_eq!(mini_swatch_color_at(&am_center, 0.50, 0.5), Rgb(50, 150, 250));
        assert_eq!(mini_swatch_color_at(&am_center, 0.95, 0.5), Rgb(20, 30, 40));
    }
}
