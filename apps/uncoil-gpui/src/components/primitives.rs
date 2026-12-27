//! Lightweight Swatch Book primitives with hairline seams, warm neutrals, and AccessKit roles.

use gpui::{
    AnyElement, Bounds, Div, ElementId, FocusHandle, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Role, SharedString, Stateful, Styled, Toggled, canvas, div, prelude::*, px,
};

use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SwatchTheme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistenceScope {
    Computer,
    Temporary,
    Device,
}

impl PersistenceScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Computer => "Applies now · Saved on this computer",
            Self::Temporary => "Temporary · Ends when disconnected",
            Self::Device => "Saved on the device · Works without uncoil",
        }
    }
}

pub fn scope_badge(scope: PersistenceScope, theme: &SwatchTheme) -> Stateful<Div> {
    div()
        .id(("scope", scope as usize))
        .role(Role::Label)
        .aria_label(scope.label())
        .flex()
        .items_center()
        .gap(px(6.0))
        .px(px(9.0))
        .py(px(3.0))
        .rounded(px(RADIUS_SM))
        .bg(theme.surface_2)
        .border_1()
        .border_color(theme.seam)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.ink_2)
        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(match scope {
            PersistenceScope::Computer => theme.ink_3,
            PersistenceScope::Temporary => theme.warn,
            PersistenceScope::Device => theme.ok,
        }))
        .child(scope.label())
}

pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    theme: &SwatchTheme,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let ink = theme.ink;
    let ground = theme.ground;
    let select = theme.select;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(!disabled)
        .h(px(34.0))
        .px(px(14.0))
        .max_w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(ink)
        .bg(ink)
        .text_color(ground)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .when(disabled, |s| s.opacity(0.38))
        .when(!disabled, |s| {
            s.hover(|h| h.opacity(0.88))
                .active(|a| a.opacity(0.78))
                .focus_visible(|f| f.border_2().border_color(select))
        })
        .child(div().min_w(px(0.0)).truncate().child(label))
}

pub fn quiet_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    theme: &SwatchTheme,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let surf2 = theme.surface_2;
    let surf3 = theme.surface_3;
    let seam2 = theme.seam_2;
    let ink = theme.ink;
    let ink3 = theme.ink_3;
    let ink4 = theme.ink_4;
    let select = theme.select;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(!disabled)
        .h(px(34.0))
        .px(px(14.0))
        .max_w_full()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(seam2)
        .bg(SwatchTheme::transparent())
        .text_color(ink)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .when(disabled, |s| s.opacity(0.38))
        .when(!disabled, |s| {
            s.hover(move |h| h.bg(surf2).border_color(ink4))
                .active(move |a| a.bg(surf3).border_color(ink3))
                .focus_visible(move |f| f.border_2().border_color(select))
        })
        .child(div().min_w(px(0.0)).truncate().child(label))
}

pub fn section_card(theme: &SwatchTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .p(px(18.0))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.seam)
        .bg(theme.surface)
}

pub fn section_title(label: impl Into<SharedString>, theme: &SwatchTheme) -> Div {
    div()
        .min_w(px(0.0))
        .truncate()
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.ink)
        .child(label.into())
}

pub fn page_title(label: impl Into<SharedString>, theme: &SwatchTheme) -> Stateful<Div> {
    let text: SharedString = label.into();
    div()
        .id(text.clone())
        .role(Role::Heading)
        .aria_label(text.clone())
        .text_size(px(20.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.ink)
        .child(text)
}

pub fn field_label(label: impl Into<SharedString>, theme: &SwatchTheme) -> Div {
    div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.ink_3).child(label.into())
}

pub fn hint_text(text: impl Into<SharedString>, theme: &SwatchTheme) -> Div {
    div().text_size(px(12.0)).line_height(px(17.5)).text_color(theme.ink_3).child(text.into())
}

pub fn outcome_line(text: impl Into<SharedString>, bad: bool, theme: &SwatchTheme) -> Stateful<Div> {
    let text: SharedString = text.into();
    let dot_col = if bad { theme.warn } else { theme.ok };
    let text_col = if bad { theme.warn } else { theme.ink_2 };
    div()
        .id(("outcome", bad as usize))
        .role(Role::Status)
        .aria_label(text.clone())
        .flex()
        .items_start()
        .gap(px(8.0))
        .text_size(px(12.0))
        .line_height(px(17.0))
        .text_color(text_col)
        .child(div().mt(px(5.0)).w(px(7.0)).h(px(7.0)).flex_shrink_0().rounded_full().bg(dot_col))
        .child(text)
}

pub fn status_dot(active: bool, warn: bool, theme: &SwatchTheme) -> Div {
    let col = if warn {
        theme.warn
    } else if active {
        theme.ok
    } else {
        theme.ink_4
    };
    div().w(px(7.0)).h(px(7.0)).flex_shrink_0().rounded_full().bg(col)
}

pub fn segmented_control<T: Copy + PartialEq + 'static>(
    id: impl Into<ElementId>,
    aria_label: impl Into<SharedString>,
    options: &[(T, &'static str)],
    selected: T,
    theme: &SwatchTheme,
    on_select: impl Fn(T, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let cb = std::rc::Rc::new(on_select);
    let label: SharedString = aria_label.into();
    let mut row = div()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .flex()
        .flex_row()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(10.0))
        .bg(theme.surface_2)
        .border_1()
        .border_color(theme.seam);

    for (idx, &(value, text)) in options.iter().enumerate() {
        let is_on = value == selected;
        let cb_item = cb.clone();
        let surf = theme.surface;
        let seam = theme.seam;
        let ink = theme.ink;
        let ink2 = theme.ink_2;
        let select = theme.select;
        row = row.child(
            div()
                .id(("seg-opt", idx))
                .role(Role::RadioButton)
                .aria_label(text)
                .focusable()
                .tab_stop(is_on)
                .flex_1()
                .min_w(px(0.0))
                .h(px(28.0))
                .px(px(10.0))
                .whitespace_nowrap()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_MD))
                .text_size(px(12.5))
                .font_weight(if is_on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if is_on { ink } else { ink2 })
                .when(is_on, |s| s.bg(surf).border_1().border_color(seam))
                .when(!is_on, |s| s.hover(move |h| h.text_color(ink)))
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_click(move |_, window, cx| cb_item(value, window, cx))
                .child(text),
        );
    }
    row
}

pub fn toggle_switch(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    hint: Option<SharedString>,
    checked: bool,
    disabled: bool,
    theme: &SwatchTheme,
    on_toggle: impl Fn(bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let track_bg = if checked { theme.ink } else { theme.surface_3 };
    let knob_bg = if checked { theme.ground } else { theme.surface };
    let select = theme.select;
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label.clone())
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .focusable()
        .tab_stop(!disabled)
        .w_full()
        .min_w(px(0.0))
        .flex()
        .items_start()
        .justify_between()
        .gap(px(14.0))
        .when(disabled, |s| s.opacity(0.45))
        .focus_visible(move |f| f.rounded(px(RADIUS_SM)).border_2().border_color(select))
        .when(!disabled, |s| s.on_click(move |_, window, cx| on_toggle(!checked, window, cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .flex_1()
                .min_w(px(0.0))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(label))
                .when_some(hint, |s, h| s.child(hint_text(h, theme))),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(38.0))
                .h(px(22.0))
                .p(px(2.0))
                .flex()
                .items_center()
                .when(checked, |s| s.justify_end())
                .when(!checked, |s| s.justify_start())
                .rounded_full()
                .bg(track_bg)
                .border_1()
                .border_color(if checked { theme.ink } else { theme.seam_2 })
                .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(knob_bg)),
        )
}

#[allow(clippy::too_many_arguments)]
pub fn slider_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value_text: impl Into<SharedString>,
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    ends: Option<(&'static str, &'static str)>,
    disabled: bool,
    theme: &SwatchTheme,
    on_change: impl Fn(f32, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    slider_row_colored(id, label, value_text, min, max, step, value, ends, disabled, None, theme, on_change)
}

#[allow(clippy::too_many_arguments)]
pub fn slider_row_colored(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value_text: impl Into<SharedString>,
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    ends: Option<(&'static str, &'static str)>,
    disabled: bool,
    fill_color: Option<Hsla>,
    theme: &SwatchTheme,
    on_change: impl Fn(f32, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let label: SharedString = label.into();
    let value_text: SharedString = value_text.into();
    let span = (max - min).max(1e-5);
    let frac = ((value - min) / span).clamp(0.0, 1.0);
    let pct = format!("{}%", (frac * 100.0).round());
    let cb = std::rc::Rc::new(on_change);
    let cb_minus = cb.clone();
    let cb_plus = cb.clone();
    let cb_key = cb.clone();
    let cb_down = cb.clone();
    let cb_move = cb;
    let step_safe = step.max(1e-4);
    let snap = move |v: f32| -> f32 {
        let clamped = v.clamp(min, max);
        (min + ((clamped - min) / step_safe).round() * step_safe).clamp(min, max)
    };
    let select = theme.select;
    let elem_id: ElementId = id.into();
    let dec_id: SharedString = format!("{elem_id}-dec").into();
    let inc_id: SharedString = format!("{elem_id}-inc").into();
    let bar_fill = fill_color.unwrap_or(theme.ink);
    let track_bounds = std::rc::Rc::new(std::cell::RefCell::new(Bounds::<Pixels>::default()));
    let tb_paint = track_bounds.clone();
    let tb_down = track_bounds.clone();
    let tb_move = track_bounds;

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .when(disabled, |s| s.opacity(0.42))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .when_some(fill_color, |s, col| {
                            s.child(div().w(px(10.0)).h(px(10.0)).flex_shrink_0().rounded_full().bg(col))
                        })
                        .child(field_label(label.clone(), theme)),
                )
                .child(
                    div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(theme.ink_2).child(value_text),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id(dec_id)
                        .role(Role::Button)
                        .aria_label(format!("Decrease {label}"))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.seam_2)
                        .text_size(px(12.0))
                        .text_color(theme.ink_2)
                        .when(!disabled, |s| {
                            let surf2 = theme.surface_2;
                            s.hover(move |h| h.bg(surf2))
                                .on_click(move |_, window, cx| cb_minus(snap(value - step_safe), window, cx))
                        })
                        .child("−"),
                )
                .child(
                    div()
                        .id(elem_id.clone())
                        .role(Role::Slider)
                        .aria_label(format!("{label}: {pct}"))
                        .aria_numeric_value(f64::from(value))
                        .aria_min_numeric_value(f64::from(min))
                        .aria_max_numeric_value(f64::from(max))
                        .focusable()
                        .tab_stop(!disabled)
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(20.0))
                        .flex()
                        .items_center()
                        .relative()
                        .focus_visible(move |f| f.rounded(px(RADIUS_SM)).border_2().border_color(select))
                        .when(!disabled, |s| {
                            s.on_key_down(move |ev: &KeyDownEvent, window, cx| {
                                let next = match ev.keystroke.key.as_str() {
                                    "left" | "down" => Some(snap(value - step_safe)),
                                    "right" | "up" => Some(snap(value + step_safe)),
                                    "home" => Some(min),
                                    "end" => Some(max),
                                    _ => None,
                                };
                                if let Some(n) = next {
                                    cx.stop_propagation();
                                    cb_key(n, window, cx);
                                }
                            })
                            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                                let b = *tb_down.borrow();
                                let w = f32::from(b.size.width);
                                if w > 1.0 {
                                    let t = (f32::from(ev.position.x - b.origin.x) / w).clamp(0.0, 1.0);
                                    cx.stop_propagation();
                                    cb_down(snap(min + t * span), window, cx);
                                }
                            })
                            .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                                if ev.pressed_button == Some(MouseButton::Left) {
                                    let b = *tb_move.borrow();
                                    let w = f32::from(b.size.width);
                                    if w > 1.0 {
                                        let t = (f32::from(ev.position.x - b.origin.x) / w).clamp(0.0, 1.0);
                                        cb_move(snap(min + t * span), window, cx);
                                    }
                                }
                            })
                        })
                        .child(
                            div().absolute().inset_0().child(
                                canvas(
                                    move |bounds: Bounds<Pixels>, _w, _cx| {
                                        *tb_paint.borrow_mut() = bounds;
                                    },
                                    |_bounds, _, _w, _cx| {},
                                )
                                .size_full(),
                            ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(5.0))
                                .rounded_full()
                                .bg(theme.surface_3)
                                .overflow_hidden()
                                .child(div().h_full().w(gpui::relative(frac)).rounded_full().bg(bar_fill)),
                        ),
                )
                .child(
                    div()
                        .id(inc_id)
                        .role(Role::Button)
                        .aria_label(format!("Increase {label}"))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.seam_2)
                        .text_size(px(12.0))
                        .text_color(theme.ink_2)
                        .when(!disabled, |s| {
                            let surf2 = theme.surface_2;
                            s.hover(move |h| h.bg(surf2))
                                .on_click(move |_, window, cx| cb_plus(snap(value + step_safe), window, cx))
                        })
                        .child("+"),
                ),
        )
        .when_some(ends, |s, (left, right)| {
            s.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.ink_3)
                    .child(left)
                    .child(right),
            )
        })
}

pub fn disclosure(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    open: bool,
    theme: &SwatchTheme,
    on_toggle: impl Fn(bool, &mut gpui::Window, &mut gpui::App) + 'static,
    body: AnyElement,
) -> Div {
    let title: SharedString = title.into();
    let select = theme.select;
    let surf2 = theme.surface_2;
    div()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.seam)
        .bg(theme.surface)
        .overflow_hidden()
        .child(
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(title.clone())
                .focusable()
                .tab_stop(true)
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(12.0))
                .hover(move |h| h.bg(surf2))
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_click(move |_, window, cx| on_toggle(!open, window, cx))
                .child(div().text_size(px(12.0)).text_color(theme.ink_3).child(if open { "▾" } else { "▸" }))
                .child(section_title(title, theme)),
        )
        .when(open, |s| s.child(div().border_t_1().border_color(theme.seam).p(px(16.0)).child(body)))
}

/// Apply a single-line keystroke edit to a string buffer (used by search, hex, and layer-name inputs).
pub fn apply_text_key(buf: &mut String, ev: &KeyDownEvent) -> bool {
    if ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform {
        return false;
    }
    match ev.keystroke.key.as_str() {
        "backspace" => {
            buf.pop();
            true
        }
        "escape" => {
            if !buf.is_empty() {
                buf.clear();
                return true;
            }
            false
        }
        "space" => {
            buf.push(' ');
            true
        }
        _ => {
            if let Some(ch) = &ev.keystroke.key_char
                && !ch.is_empty()
                && ch.chars().all(|c| !c.is_control())
            {
                buf.push_str(ch);
                return true;
            }
            false
        }
    }
}

pub fn text_input_box(
    id: impl Into<ElementId>,
    aria_label: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    value: &str,
    focus_handle: &FocusHandle,
    theme: &SwatchTheme,
    on_key: impl Fn(&KeyDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let placeholder: SharedString = placeholder.into();
    let display: SharedString = if value.is_empty() { placeholder } else { value.to_string().into() };
    let text_col = if value.is_empty() { theme.ink_3 } else { theme.ink };
    let select = theme.select;
    div()
        .id(id)
        .role(Role::TextInput)
        .aria_label(aria_label.into())
        .track_focus(focus_handle)
        .tab_stop(true)
        .h(px(34.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(theme.seam_2)
        .bg(theme.surface)
        .text_size(px(13.0))
        .text_color(text_col)
        .focus_visible(move |f| f.border_2().border_color(select))
        .on_key_down(on_key)
        .child(display)
}
