//! Complete parameter editor for all 11 `uncoil_core::effect::Effect` variants.

use gpui::{Div, FontWeight, ParentElement, Role, Styled, div, prelude::*, px, rgba};
use uncoil_core::color::Rgb;
use uncoil_core::effect::{Effect, MeterBackground, MeterOrigin, MeterPalette};

use crate::components::gel_picker::gel_picker;
use crate::components::primitives::{
    field_label, hint_text, quiet_button, segmented_control, slider_row, toggle_switch,
};
use crate::theme::{RADIUS_SM, SwatchTheme, rgb_to_hsla};

const MAX_COLORS: usize = 8;
const DEFAULT_PALETTE: &[Rgb] = &[
    Rgb(224, 163, 62),
    Rgb(77, 127, 184),
    Rgb(224, 85, 154),
    Rgb(42, 157, 143),
    Rgb(154, 124, 224),
    Rgb(243, 211, 107),
    Rgb(215, 38, 46),
    Rgb(106, 168, 79),
];

fn next_palette_color(existing: &[Rgb]) -> Rgb {
    DEFAULT_PALETTE
        .iter()
        .copied()
        .find(|cand| !existing.contains(cand))
        .unwrap_or(DEFAULT_PALETTE[existing.len() % DEFAULT_PALETTE.len()])
}

type ColorsCallback = std::rc::Rc<dyn Fn(Vec<Rgb>, &mut gpui::Window, &mut gpui::App)>;
type SlotCallback = std::rc::Rc<dyn Fn(usize, &mut gpui::Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
fn multi_color_editor(
    picker_id: &'static str,
    auto_label: &'static str,
    seed_default: Rgb,
    colors: Vec<Rgb>,
    selected_slot: usize,
    theme: &SwatchTheme,
    on_colors: ColorsCallback,
    on_select_slot: SlotCallback,
) -> Div {
    let custom_mode = !colors.is_empty();
    let cb_mode = on_colors.clone();
    let slot_mode = on_select_slot.clone();
    let mut box_col = div().flex().flex_col().gap(px(10.0)).child(segmented_control(
        "fx-multi-mode",
        "Colours",
        &[(false, auto_label), (true, "Custom colours")],
        custom_mode,
        theme,
        move |is_custom, w, cx| {
            slot_mode(0, w, cx);
            if is_custom {
                cb_mode(vec![seed_default], w, cx);
            } else {
                cb_mode(Vec::new(), w, cx);
            }
        },
    ));

    if custom_mode {
        let active_slot = selected_slot.min(colors.len() - 1);
        let cb_rm = on_colors.clone();
        let cb_add = on_colors.clone();
        let cb_pick = on_colors;
        let slot_rm = on_select_slot.clone();
        let slot_add = on_select_slot.clone();
        let colors_rm = colors.clone();
        let colors_add = colors.clone();
        let colors_pick = colors.clone();

        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(field_label(format!("Palette ({} of {MAX_COLORS})", colors.len()), theme))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when(colors.len() > 1, |s| {
                        s.child(
                            quiet_button("palette-remove", "Remove", false, theme)
                                .aria_label(format!("Remove colour {}", active_slot + 1))
                                .h(px(26.0))
                                .px(px(8.0))
                                .on_click(move |_, w, cx| {
                                    let mut next = colors_rm.clone();
                                    next.remove(active_slot);
                                    let next_slot = active_slot.min(next.len().saturating_sub(1));
                                    slot_rm(next_slot, w, cx);
                                    cb_rm(next, w, cx);
                                }),
                        )
                    })
                    .when(colors.len() < MAX_COLORS, |s| {
                        s.child(
                            quiet_button("palette-add", "Add colour", false, theme).h(px(26.0)).px(px(8.0)).on_click(
                                move |_, w, cx| {
                                    let mut next = colors_add.clone();
                                    next.push(next_palette_color(&next));
                                    let next_slot = next.len() - 1;
                                    slot_add(next_slot, w, cx);
                                    cb_add(next, w, cx);
                                },
                            ),
                        )
                    }),
            );

        let mut slots_row = div()
            .id("palette-slots")
            .role(Role::Group)
            .aria_label("Custom colour slots")
            .flex()
            .flex_wrap()
            .gap(px(4.0));
        for (idx, &c) in colors.iter().enumerate() {
            let is_on = idx == active_slot;
            let on_sel = on_select_slot.clone();
            let surf2 = theme.surface_2;
            let seam = theme.seam;
            let select = theme.select;
            let ink = theme.ink;
            let ink2 = theme.ink_2;
            slots_row = slots_row.child(
                div()
                    .id(("palette-slot", idx))
                    .role(Role::Button)
                    .aria_label(format!("Colour {}: {}", idx + 1, c.to_hex().to_ascii_uppercase()))
                    .focusable()
                    .tab_stop(true)
                    .h(px(28.0))
                    .px(px(7.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if is_on { select } else { seam })
                    .when(is_on, |s| s.border_2().border_color(select).bg(surf2))
                    .bg(theme.surface)
                    .hover(move |h| h.bg(surf2))
                    .text_size(px(12.0))
                    .font_weight(if is_on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if is_on { ink } else { ink2 })
                    .on_click(move |_, w, cx| on_sel(idx, w, cx))
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(rgba(0x00000026))
                            .bg(rgb_to_hsla(c)),
                    )
                    .child(format!("{}", idx + 1)),
            );
        }

        let picker_label = if colors.len() == 1 { "Colour".into() } else { format!("Colour {}", active_slot + 1) };
        box_col = box_col.child(head).child(slots_row).child(gel_picker(
            picker_id,
            picker_label,
            Some(colors[active_slot]),
            false,
            theme,
            move |opt, w, cx| {
                if let Some(c) = opt {
                    let mut next = colors_pick.clone();
                    if let Some(slot) = next.get_mut(active_slot) {
                        *slot = c;
                    }
                    cb_pick(next, w, cx);
                }
            },
        ));
    }

    box_col
}

fn fmt_secs(v: f32) -> String {
    if v < 10.0 { format!("{v:.1} s") } else { format!("{:.0} s", v.round()) }
}

fn fmt_pct(v: f32) -> String {
    format!("{:.0}%", (v * 100.0).round())
}

pub fn effect_settings_panel(
    effect: &Effect,
    selected_slot: usize,
    theme: &SwatchTheme,
    on_update: impl Fn(Effect, &mut gpui::Window, &mut gpui::App) + 'static,
    on_select_slot: impl Fn(usize, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let cb = std::rc::Rc::new(on_update);
    let slot_cb = std::rc::Rc::new(on_select_slot);
    let mut col = div().flex().flex_col().gap(px(12.0));

    match effect.clone() {
        Effect::Wave { angle_deg, period_s, wavelength, reverse } => {
            let c1 = cb.clone();
            let c2 = cb.clone();
            let c3 = cb.clone();
            let c4 = cb;
            col = col
                .child(slider_row(
                    "fx-angle",
                    "Direction",
                    format!("{:.0}°", angle_deg.round()),
                    0.0,
                    355.0,
                    5.0,
                    angle_deg,
                    Some(("0°", "355°")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Wave { angle_deg: v, period_s, wavelength, reverse }, w, cx),
                ))
                .child(slider_row(
                    "fx-period",
                    "Cycle time",
                    fmt_secs(period_s),
                    2.0,
                    40.0,
                    1.0,
                    period_s,
                    Some(("Fast", "Slow")),
                    false,
                    theme,
                    move |v, w, cx| c2(Effect::Wave { angle_deg, period_s: v, wavelength, reverse }, w, cx),
                ))
                .child(slider_row(
                    "fx-wave",
                    "Band width",
                    format!("{wavelength:.0} u"),
                    8.0,
                    60.0,
                    2.0,
                    wavelength,
                    Some(("Tight", "Wide")),
                    false,
                    theme,
                    move |v, w, cx| c3(Effect::Wave { angle_deg, period_s, wavelength: v, reverse }, w, cx),
                ))
                .child(toggle_switch("fx-rev", "Reverse direction", None, reverse, false, theme, move |v, w, cx| {
                    c4(Effect::Wave { angle_deg, period_s, wavelength, reverse: v }, w, cx)
                }));
        }
        Effect::Spectrum { period_s } => {
            let c1 = cb;
            col = col.child(slider_row(
                "fx-spec-period",
                "Cycle time",
                fmt_secs(period_s),
                2.0,
                60.0,
                1.0,
                period_s,
                Some(("Fast", "Slow")),
                false,
                theme,
                move |v, w, cx| c1(Effect::Spectrum { period_s: v }, w, cx),
            ));
        }
        Effect::Static { color } => {
            let c1 = cb;
            col = col.child(gel_picker("fx-static-gel", "Colour", Some(color), false, theme, move |opt, w, cx| {
                if let Some(c) = opt {
                    c1(Effect::Static { color: c }, w, cx);
                }
            }));
        }
        Effect::Breathing { colors, period_s } => {
            let c1 = cb.clone();
            let c2 = cb;
            let colors_for_slider = colors.clone();
            let on_colors: ColorsCallback =
                std::rc::Rc::new(move |next, w, cx| c2(Effect::Breathing { colors: next, period_s }, w, cx));
            col = col
                .child(multi_color_editor(
                    "fx-breath-gel",
                    "Rainbow",
                    Rgb(224, 163, 62),
                    colors,
                    selected_slot,
                    theme,
                    on_colors,
                    slot_cb,
                ))
                .child(slider_row(
                    "fx-breath-period",
                    "Breath time",
                    fmt_secs(period_s),
                    2.0,
                    20.0,
                    0.5,
                    period_s,
                    Some(("Fast", "Slow")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Breathing { colors: colors_for_slider.clone(), period_s: v }, w, cx),
                ));
        }
        Effect::Starlight { colors, density, twinkle_s } => {
            let c1 = cb.clone();
            let c2 = cb.clone();
            let c3 = cb;
            let colors_a = colors.clone();
            let colors_b = colors.clone();
            let on_colors: ColorsCallback =
                std::rc::Rc::new(move |next, w, cx| c3(Effect::Starlight { colors: next, density, twinkle_s }, w, cx));
            col = col
                .child(multi_color_editor(
                    "fx-star-gel",
                    "Random",
                    Rgb(255, 244, 192),
                    colors,
                    selected_slot,
                    theme,
                    on_colors,
                    slot_cb,
                ))
                .child(slider_row(
                    "fx-star-density",
                    "Density",
                    fmt_pct(density),
                    0.05,
                    0.8,
                    0.05,
                    density,
                    Some(("Sparse", "Busy")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Starlight { colors: colors_a.clone(), density: v, twinkle_s }, w, cx),
                ))
                .child(slider_row(
                    "fx-star-twinkle",
                    "Twinkle time",
                    fmt_secs(twinkle_s),
                    0.5,
                    5.0,
                    0.1,
                    twinkle_s,
                    Some(("Quick", "Slow")),
                    false,
                    theme,
                    move |v, w, cx| c2(Effect::Starlight { colors: colors_b.clone(), density, twinkle_s: v }, w, cx),
                ));
        }
        Effect::Fire { speed, height } => {
            let c1 = cb.clone();
            let c2 = cb;
            col = col
                .child(slider_row(
                    "fx-fire-speed",
                    "Speed",
                    format!("{speed:.2}×"),
                    0.25,
                    3.0,
                    0.25,
                    speed,
                    Some(("Calm", "Fast")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Fire { speed: v, height }, w, cx),
                ))
                .child(slider_row(
                    "fx-fire-height",
                    "Flame height",
                    fmt_pct(height),
                    0.1,
                    1.0,
                    0.05,
                    height,
                    Some(("Low", "Full")),
                    false,
                    theme,
                    move |v, w, cx| c2(Effect::Fire { speed, height: v }, w, cx),
                ));
        }
        Effect::Wheel { period_s, reverse, center } => {
            let c1 = cb.clone();
            let c2 = cb.clone();
            let c3 = cb;
            let center_text =
                center.map(|[x, y]| format!("Custom ({x:.2} u, {y:.2} u)")).unwrap_or_else(|| "Keyboard centre".into());
            col = col
                .child(slider_row(
                    "fx-wheel-period",
                    "Turn time",
                    fmt_secs(period_s),
                    1.5,
                    30.0,
                    0.5,
                    period_s,
                    Some(("Fast", "Slow")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Wheel { period_s: v, reverse, center }, w, cx),
                ))
                .child(toggle_switch("fx-wheel-rev", "Reverse spin", None, reverse, false, theme, move |v, w, cx| {
                    c2(Effect::Wheel { period_s, reverse: v, center }, w, cx)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(field_label(format!("Pivot: {center_text}"), theme))
                        .when(center.is_some(), |s| {
                            s.child(
                                quiet_button("fx-wheel-reset", "Reset pivot", false, theme)
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .on_click(move |_, w, cx| {
                                        c3(Effect::Wheel { period_s, reverse, center: None }, w, cx);
                                    }),
                            )
                        }),
                )
                .child(hint_text("Drag the crosshair on the desk preview to move the centre.", theme));
        }
        Effect::Reactive { color, fade_s } => {
            let c1 = cb.clone();
            let c2 = cb;
            col = col
                .child(hint_text(
                    "Reads only key positions and timestamps in memory to light the pressed key. Never logs, stores, or sends what you type.",
                    theme,
                ))
                .child(slider_row(
                    "fx-react-fade",
                    "Fade time",
                    fmt_secs(fade_s),
                    0.2,
                    4.0,
                    0.1,
                    fade_s,
                    Some(("Quick", "Long")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Reactive { color, fade_s: v }, w, cx),
                ))
                .child(gel_picker("fx-react-gel", "Colour", color, true, theme, move |opt, w, cx| {
                    c2(Effect::Reactive { color: opt, fade_s }, w, cx);
                }));
        }
        Effect::Ripple { color, speed, width, fade_s } => {
            let c1 = cb.clone();
            let c2 = cb.clone();
            let c3 = cb.clone();
            let c4 = cb;
            col = col
                .child(hint_text(
                    "Reads only key positions and timestamps in memory to start each ring. Never logs, stores, or sends what you type.",
                    theme,
                ))
                .child(slider_row(
                    "fx-rip-speed",
                    "Spread speed",
                    format!("{speed:.0} u/s"),
                    4.0,
                    30.0,
                    1.0,
                    speed,
                    Some(("Slow", "Fast")),
                    false,
                    theme,
                    move |v, w, cx| c1(Effect::Ripple { color, speed: v, width, fade_s }, w, cx),
                ))
                .child(slider_row(
                    "fx-rip-width",
                    "Ring width",
                    format!("{width:.1} u"),
                    0.5,
                    5.0,
                    0.5,
                    width,
                    Some(("Thin", "Wide")),
                    false,
                    theme,
                    move |v, w, cx| c2(Effect::Ripple { color, speed, width: v, fade_s }, w, cx),
                ))
                .child(slider_row(
                    "fx-rip-fade",
                    "Fade time",
                    fmt_secs(fade_s),
                    0.3,
                    4.0,
                    0.1,
                    fade_s,
                    Some(("Quick", "Long")),
                    false,
                    theme,
                    move |v, w, cx| c3(Effect::Ripple { color, speed, width, fade_s: v }, w, cx),
                ))
                .child(gel_picker("fx-rip-gel", "Colour", color, true, theme, move |opt, w, cx| {
                    c4(Effect::Ripple { color: opt, speed, width, fade_s }, w, cx);
                }));
        }
        Effect::AudioMeter { sensitivity, origin, palette, color, background, background_color } => {
            let c1 = cb.clone();
            let c2 = cb.clone();
            let c3 = cb.clone();
            let c4 = cb.clone();
            let c5 = cb.clone();
            let c6 = cb;
            col = col
                .child(hint_text(
                    "Reads only the output peak volume level from the OS audio mixer. No audio samples are captured or stored.",
                    theme,
                ))
                .child(slider_row(
                    "fx-audio-sens",
                    "Sensitivity",
                    format!("{sensitivity:.1}×"),
                    0.2,
                    3.0,
                    0.1,
                    sensitivity,
                    Some(("Low", "High")),
                    false,
                    theme,
                    move |v, w, cx| {
                        c1(
                            Effect::AudioMeter {
                                sensitivity: v,
                                origin,
                                palette,
                                color,
                                background,
                                background_color,
                            },
                            w,
                            cx,
                        );
                    },
                ))
                .child(field_label("Origin", theme))
                .child(segmented_control(
                    "fx-audio-origin",
                    "Audio meter origin",
                    &[(MeterOrigin::Left, "Left"), (MeterOrigin::Center, "Centre")],
                    origin,
                    theme,
                    move |v, w, cx| {
                        c2(
                            Effect::AudioMeter {
                                sensitivity,
                                origin: v,
                                palette,
                                color,
                                background,
                                background_color,
                            },
                            w,
                            cx,
                        );
                    },
                ))
                .child(field_label("Palette", theme))
                .child(segmented_control(
                    "fx-audio-palette",
                    "Audio meter palette",
                    &[
                        (MeterPalette::Meter, "Meter"),
                        (MeterPalette::Single, "Single"),
                        (MeterPalette::Rainbow, "Rainbow"),
                    ],
                    palette,
                    theme,
                    move |v, w, cx| {
                        let next_color = if v == MeterPalette::Single && color.is_none() {
                            Some(Rgb(224, 163, 62))
                        } else {
                            color
                        };
                        c3(
                            Effect::AudioMeter {
                                sensitivity,
                                origin,
                                palette: v,
                                color: next_color,
                                background,
                                background_color,
                            },
                            w,
                            cx,
                        );
                    },
                ))
                .when(palette == MeterPalette::Single, |s| {
                    s.child(gel_picker(
                        "fx-audio-col",
                        "Meter colour",
                        Some(color.unwrap_or(Rgb(224, 163, 62))),
                        false,
                        theme,
                        move |opt, w, cx| {
                            c4(
                                Effect::AudioMeter {
                                    sensitivity,
                                    origin,
                                    palette,
                                    color: opt,
                                    background,
                                    background_color,
                                },
                                w,
                                cx,
                            );
                        },
                    ))
                })
                .child(field_label("Unlit background", theme))
                .child(segmented_control(
                    "fx-audio-bg",
                    "Audio meter background",
                    &[
                        (MeterBackground::Transparent, "Clear"),
                        (MeterBackground::Off, "Off"),
                        (MeterBackground::Color, "Colour"),
                    ],
                    background,
                    theme,
                    move |v, w, cx| {
                        let next_bg_color = if v == MeterBackground::Color && background_color.is_none() {
                            Some(Rgb(38, 198, 218))
                        } else {
                            background_color
                        };
                        c5(
                            Effect::AudioMeter {
                                sensitivity,
                                origin,
                                palette,
                                color,
                                background: v,
                                background_color: next_bg_color,
                            },
                            w,
                            cx,
                        );
                    },
                ))
                .when(background == MeterBackground::Color, |s| {
                    s.child(gel_picker(
                        "fx-audio-bg-col",
                        "Background colour",
                        Some(background_color.unwrap_or(Rgb(38, 198, 218))),
                        false,
                        theme,
                        move |opt, w, cx| {
                            c6(
                                Effect::AudioMeter {
                                    sensitivity,
                                    origin,
                                    palette,
                                    color,
                                    background,
                                    background_color: opt,
                                },
                                w,
                                cx,
                            );
                        },
                    ))
                });
        }
        Effect::Off => {
            col = col.child(hint_text("All lights covered by this target stay off.", theme));
        }
        Effect::Studio { .. } => {
            col = col.child(hint_text("Layered composition. Open Studio to edit layers and masks.", theme));
        }
    }

    col
}
