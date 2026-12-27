//! Named lighting-gel colour picker (optional Rainbow first) plus live preview swatch,
//! hex readout, and pointer-draggable RGB sliders.

use gpui::{Div, ElementId, FontWeight, ParentElement, Role, SharedString, Styled, div, prelude::*, px, rgba};
use uncoil_core::color::Rgb;

use crate::art::catalog::GEL_SWATCHES;
use crate::components::primitives::{field_label, slider_row_colored};
use crate::theme::{RADIUS_MD, SwatchTheme, rgb_to_hsla};

fn rainbow_bars(width: f32, height: f32, radius: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0x00000022))
        .child(div().flex_1().bg(rgba(0xFF0060FF)))
        .child(div().flex_1().bg(rgba(0xFFE600FF)))
        .child(div().flex_1().bg(rgba(0x2BD94AFF)))
        .child(div().flex_1().bg(rgba(0x00B3FFFF)))
}

pub fn gel_picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: Option<Rgb>,
    allow_rainbow: bool,
    theme: &SwatchTheme,
    on_change: impl Fn(Option<Rgb>, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let elem_id: ElementId = id.into();
    let id_prefix = elem_id.to_string();
    let label: SharedString = label.into();
    let cb = std::rc::Rc::new(on_change);
    let mut options: Vec<(&'static str, Option<Rgb>)> = Vec::with_capacity(GEL_SWATCHES.len() + 1);
    if allow_rainbow {
        options.push(("Rainbow", None));
    }
    for &(name, rgb) in GEL_SWATCHES {
        options.push((name, Some(rgb)));
    }

    let mut grid = div().w_full().min_w(px(0.0)).flex().flex_row().flex_wrap().gap(px(4.0));
    for (idx, (name, opt_rgb)) in options.into_iter().enumerate() {
        let selected = value == opt_rgb;
        let cb_item = cb.clone();
        let surf2 = theme.surface_2;
        let seam2 = theme.seam_2;
        let select = theme.select;
        let ink = theme.ink;
        let ink2 = theme.ink_2;
        let chip_col = opt_rgb.map(rgb_to_hsla).unwrap_or_else(|| rgba(0xE0A33EFF).into());
        let chip_id: SharedString = format!("{id_prefix}-chip-{idx}").into();

        let swatch_el = if opt_rgb.is_none() {
            rainbow_bars(14.0, 18.0, 3.0)
        } else {
            div()
                .w(px(14.0))
                .h(px(18.0))
                .rounded(px(3.0))
                .flex_shrink_0()
                .border_1()
                .border_color(rgba(0x00000022))
                .bg(chip_col)
        };

        grid = grid.child(
            div()
                .id(chip_id)
                .role(Role::RadioButton)
                .aria_label(name)
                .focusable()
                .tab_stop(selected || idx == 0)
                .w(px(124.0))
                .h(px(30.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(7.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(if selected { select } else { SwatchTheme::transparent() })
                .text_size(px(12.0))
                .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .text_color(if selected { ink } else { ink2 })
                .hover(move |h| h.bg(surf2).border_color(seam2).text_color(ink))
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_click(move |_, window, cx| cb_item(opt_rgb, window, cx))
                .child(swatch_el)
                .child(div().min_w(px(0.0)).truncate().child(name)),
        );
    }

    let cur = value.unwrap_or(Rgb(0xE0, 0xA3, 0x3E));
    let hex_label = value.map(|c| c.to_hex().to_ascii_uppercase()).unwrap_or_else(|| "Rainbow".into());
    let preview_swatch = match value {
        Some(c) => div()
            .w(px(28.0))
            .h(px(18.0))
            .rounded(px(4.0))
            .flex_shrink_0()
            .border_1()
            .border_color(rgba(0x00000026))
            .bg(rgb_to_hsla(c)),
        None => rainbow_bars(28.0, 18.0, 4.0),
    };
    let r_id: SharedString = format!("{id_prefix}-r").into();
    let g_id: SharedString = format!("{id_prefix}-g").into();
    let b_id: SharedString = format!("{id_prefix}-b").into();
    let cb_r = cb.clone();
    let cb_g = cb.clone();
    let cb_b = cb;

    div()
        .id(elem_id)
        .role(Role::RadioGroup)
        .aria_label(label.clone())
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(div().flex().items_center().justify_between().gap(px(8.0)).child(field_label(label, theme)).child(
            div().flex().items_center().gap(px(6.0)).child(preview_swatch).child(
                div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.ink_2).child(hex_label),
            ),
        ))
        .child(grid)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .pt(px(4.0))
                .border_t_1()
                .border_color(theme.seam)
                .child(slider_row_colored(
                    r_id,
                    "Red",
                    cur.0.to_string(),
                    0.0,
                    255.0,
                    5.0,
                    f32::from(cur.0),
                    None,
                    false,
                    Some(rgba(0xD7262EFF).into()),
                    theme,
                    move |v, w, cx| cb_r(Some(Rgb(v.round() as u8, cur.1, cur.2)), w, cx),
                ))
                .child(slider_row_colored(
                    g_id,
                    "Green",
                    cur.1.to_string(),
                    0.0,
                    255.0,
                    5.0,
                    f32::from(cur.1),
                    None,
                    false,
                    Some(rgba(0x2F8A4CFF).into()),
                    theme,
                    move |v, w, cx| cb_g(Some(Rgb(cur.0, v.round() as u8, cur.2)), w, cx),
                ))
                .child(slider_row_colored(
                    b_id,
                    "Blue",
                    cur.2.to_string(),
                    0.0,
                    255.0,
                    5.0,
                    f32::from(cur.2),
                    None,
                    false,
                    Some(rgba(0x3A63C4FF).into()),
                    theme,
                    move |v, w, cx| cb_b(Some(Rgb(cur.0, cur.1, v.round() as u8)), w, cx),
                )),
        )
        .into_any_element()
        .into_div_fallback(theme)
}

trait IntoDivFallback {
    fn into_div_fallback(self, theme: &SwatchTheme) -> Div;
}
impl IntoDivFallback for gpui::AnyElement {
    fn into_div_fallback(self, _theme: &SwatchTheme) -> Div {
        div().child(self)
    }
}
