//! 15×5 mini keyboard effect swatch rendered directly via `uncoil_core::effect::Effect`.
//! Deterministic still when inactive, paused, or under reduced motion; live when active.

use gpui::{Bounds, Pixels, Window, canvas, fill, point, px, rgba, size};
use uncoil_core::effect::{Bounds as EffectBounds, Effect, Inputs, Press};

use crate::theme::cap_fill_for_swatch;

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
}
