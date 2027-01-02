//! Interactive keyboard diagram for the Keys screen with roving 2D arrow-key navigation,
//! `Home`/`End`, `Space`/`Enter` selection, named gel top tabs, neutral `changed` dots, and sub-legends.

use gpui::{FontWeight, KeyDownEvent, ParentElement, Role, SharedString, Styled, div, prelude::*, px, relative};
use std::collections::{HashMap, HashSet};
use uncoil_core::layout::{PlacedDevice, Shape};

use crate::art::catalog::legend_for;
use crate::art::keyboards::{board_extent, is_strip_led, key_frames, keyboard_art};
use crate::theme::{GelKind, RADIUS_LG, RADIUS_SM, SwatchTheme, oklab_mix};

#[derive(Debug, Clone)]
pub struct CapInfo {
    pub sub: Option<String>,
    pub gel: Option<GelKind>,
    pub changed: bool,
    pub tone: Option<f32>,
    pub fixed: bool,
    pub label: String,
}

impl CapInfo {
    pub fn aria_label(&self) -> String {
        let lower = self.label.to_ascii_lowercase();
        if !self.changed || lower.contains("changed") || lower.contains("modified") {
            self.label.clone()
        } else {
            format!("{}, changed", self.label)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDir {
    Left,
    Right,
    Up,
    Down,
}

/// Roving 2D spatial neighbor search matching `Keyboard.svelte`.
pub fn find_neighbor(keys: &[&Shape], cur: &Shape, dir: NavDir) -> Option<String> {
    let mut best_same_row: Option<(&Shape, f32)> = None;
    let mut best_fallback: Option<(&Shape, f32)> = None;

    for &cand in keys {
        if cand.name == cur.name {
            continue;
        }
        match dir {
            NavDir::Left | NavDir::Right => {
                let primary = if dir == NavDir::Right { cand.x - cur.x } else { cur.x - cand.x };
                if primary <= 0.1 {
                    continue;
                }
                let y_overlap =
                    (cur.y + cur.h * 0.5).min(cand.y + cand.h * 0.5) - (cur.y - cur.h * 0.5).max(cand.y - cand.h * 0.5);
                let edge_gap = if dir == NavDir::Right {
                    ((cand.x - cand.w * 0.5) - (cur.x + cur.w * 0.5)).max(0.0)
                } else {
                    ((cur.x - cur.w * 0.5) - (cand.x + cand.w * 0.5)).max(0.0)
                };
                let dy = (cand.y - cur.y).abs();
                if y_overlap > 0.2 {
                    let score = edge_gap + dy * 0.5;
                    if best_same_row.is_none_or(|(_, bs)| score < bs) {
                        best_same_row = Some((cand, score));
                    }
                } else if dy <= primary * 1.5 {
                    let score = edge_gap + dy * 4.0;
                    if best_fallback.is_none_or(|(_, bs)| score < bs) {
                        best_fallback = Some((cand, score));
                    }
                }
            }
            NavDir::Up | NavDir::Down => {
                let primary = if dir == NavDir::Down { cand.y - cur.y } else { cur.y - cand.y };
                if primary <= 0.25 {
                    continue;
                }
                let y_gap = if dir == NavDir::Down {
                    ((cand.y - cand.h * 0.5) - (cur.y + cur.h * 0.5)).max(0.0)
                } else {
                    ((cur.y - cur.h * 0.5) - (cand.y + cand.h * 0.5)).max(0.0)
                };
                let cx_dist = ((cand.x - cand.w * 0.5) - cur.x).max(cur.x - (cand.x + cand.w * 0.5)).max(0.0);
                let score = y_gap * 2.2 + cx_dist * 3.5 + (cand.x - cur.x).abs() * 0.02;
                if best_fallback.is_none_or(|(_, bs)| score < bs) {
                    best_fallback = Some((cand, score));
                }
            }
        }
    }

    best_same_row.or(best_fallback).map(|(s, _)| s.name.clone())
}

#[allow(clippy::too_many_arguments)]
pub fn keyboard_diagram(
    device: &PlacedDevice,
    caps: &HashMap<String, CapInfo>,
    selected: Option<&str>,
    focused_key: Option<&str>,
    board_w: f32,
    theme: &SwatchTheme,
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
    on_focus_move: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let sel_set = selected.map(|s| HashSet::from([s.to_string()]));
    keyboard_diagram_multi(device, caps, sel_set.as_ref(), focused_key, board_w, false, theme, on_select, on_focus_move)
}

#[allow(clippy::too_many_arguments)]
pub fn keyboard_diagram_multi(
    device: &PlacedDevice,
    caps: &HashMap<String, CapInfo>,
    selected_keys: Option<&HashSet<String>>,
    focused_key: Option<&str>,
    board_w: f32,
    keep_sub: bool,
    theme: &SwatchTheme,
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
    on_focus_move: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let ext = board_extent(device, 0.35);
    let art = keyboard_art(&device.id);
    let w_units = ext.width();
    let h_units = ext.height();
    let scale = (board_w / w_units).max(18.0);
    let total_w = w_units * scale;
    let total_h = h_units * scale;

    let keys: Vec<&Shape> = device.shapes.iter().filter(|s| s.is_key && !is_strip_led(&s.name)).collect();
    let mut interactive_keys: Vec<&Shape> =
        keys.iter().copied().filter(|s| caps.get(&s.name).is_some_and(|c| !c.fixed)).collect();
    interactive_keys.sort_by(|a, b| if (a.y - b.y).abs() > 0.45 { a.y.total_cmp(&b.y) } else { a.x.total_cmp(&b.x) });

    let tab_stop = focused_key
        .filter(|k| interactive_keys.iter().any(|s| s.name == *k))
        .or_else(|| {
            selected_keys
                .and_then(|set| interactive_keys.iter().find(|s| set.contains(&s.name)).map(|s| s.name.as_str()))
        })
        .or_else(|| interactive_keys.first().map(|s| s.name.as_str()));

    let cb_sel = std::rc::Rc::new(on_select);
    let cb_foc = std::rc::Rc::new(on_focus_move);

    let mut root = div()
        .id(("kb-diagram", 0usize))
        .role(Role::Group)
        .aria_label(format!("{} keyboard", device.name))
        .relative()
        .w(px(total_w))
        .h(px(total_h));

    // Case shell
    let (cx, cy, cw, ch) = if let Some(a) = art {
        (ext.ox + a.case[0], ext.oy + a.case[1], a.case[2] - a.case[0], a.case[3] - a.case[1])
    } else {
        (device.x, device.y, device.w, device.h)
    };
    root = root.child(
        div()
            .absolute()
            .left(px((cx - ext.x0) * scale))
            .top(px((cy - ext.y0) * scale))
            .w(px(cw * scale))
            .h(px(ch * scale))
            .rounded(px(RADIUS_LG))
            .bg(theme.case)
            .border_1()
            .border_color(theme.case_edge),
    );

    // Front lip with subtle uncoil mark
    if let Some(a) = art
        && let Some(lip) = a.lip
    {
        root = root.child(
            div()
                .absolute()
                .left(px((cx - ext.x0) * scale))
                .top(px((ext.oy + lip - ext.y0) * scale))
                .w(px(cw * scale))
                .h(px((a.case[3] - lip) * scale))
                .border_t_1()
                .border_color(theme.seam_line)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px((scale * 0.22).clamp(8.0, 12.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.seam_line)
                .child("uncoil"),
        );
    }

    // Recessed key group frames
    let own_frames = art.map(|a| a.frames.as_slice()).unwrap_or(&[]);
    for group in key_frames(&keys, own_frames, 0.1, 0.2) {
        for [fx, fy, fw, fh] in group {
            root = root.child(
                div()
                    .absolute()
                    .left(px((fx - ext.x0) * scale))
                    .top(px((fy - ext.y0) * scale))
                    .w(px(fw * scale))
                    .h(px(fh * scale))
                    .rounded(px(4.0))
                    .bg(theme.plate),
            );
        }
    }

    // OLED cutout & side dial (BlackWidow V4 Pro 75%)
    if let Some(a) = art {
        if let Some([ox_o, oy_o, ow_o, oh_o]) = a.oled {
            root = root.child(
                div()
                    .absolute()
                    .left(px((ext.ox + ox_o - ext.x0) * scale))
                    .top(px((ext.oy + oy_o - ext.y0) * scale))
                    .w(px(ow_o * scale))
                    .h(px(oh_o * scale))
                    .rounded(px(4.0))
                    .bg(gpui::rgba(0x1A1816FF))
                    .border_1()
                    .border_color(theme.case_edge),
            );
        }
        if let Some([dt, db]) = a.side_dial {
            root = root.child(
                div()
                    .absolute()
                    .left(px((ext.ox + a.case[2] - 0.3 - ext.x0) * scale))
                    .top(px((ext.oy + dt - ext.y0) * scale))
                    .w(px(0.48 * scale))
                    .h(px((db - dt) * scale))
                    .rounded(px(3.0))
                    .bg(theme.cap_skirt)
                    .border_1()
                    .border_color(theme.case_edge),
            );
        }
    }

    let neighbor_map: HashMap<String, [Option<String>; 4]> = interactive_keys
        .iter()
        .map(|s| {
            (
                s.name.clone(),
                [
                    find_neighbor(&interactive_keys, s, NavDir::Left),
                    find_neighbor(&interactive_keys, s, NavDir::Right),
                    find_neighbor(&interactive_keys, s, NavDir::Up),
                    find_neighbor(&interactive_keys, s, NavDir::Down),
                ],
            )
        })
        .collect();
    let first_name = interactive_keys.first().map(|s| s.name.clone());
    let last_name = interactive_keys.last().map(|s| s.name.clone());

    for (idx, s) in keys.iter().enumerate() {
        let cap = caps.get(&s.name);
        let legend = legend_for(&s.name).to_string();
        let kw = (s.w - 0.14).max(0.3) * scale;
        let kh = (s.h - 0.14).max(0.3) * scale;
        let kx = (s.x - ext.x0) * scale - kw * 0.5;
        let ky = (s.y - ext.y0) * scale - kh * 0.5;
        let is_selected = selected_keys.is_some_and(|set| set.contains(&s.name));
        let is_fixed = cap.is_none_or(|c| c.fixed);
        let show_sub = keep_sub || board_w >= 640.0;

        if is_fixed {
            root = root.child(
                div()
                    .absolute()
                    .left(px(kx))
                    .top(px(ky))
                    .w(px(kw))
                    .h(px(kh))
                    .rounded(px(RADIUS_SM))
                    .bg(theme.cap_skirt)
                    .border_1()
                    .border_color(theme.cap_edge)
                    .opacity(0.45)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px((scale * 0.25).clamp(9.0, 12.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink_3)
                    .child(legend),
            );
            continue;
        }

        let cap = cap.expect("checked non-fixed");
        let name_click = s.name.clone();
        let name_key = s.name.clone();
        let aria: SharedString = cap.aria_label().into();
        let cb_s = cb_sel.clone();
        let cb_sk = cb_sel.clone();
        let cb_f = cb_foc.clone();
        let neighbors = neighbor_map.get(&s.name).cloned().unwrap_or([None, None, None, None]);
        let first_n = first_name.clone();
        let last_n = last_name.clone();
        let is_tab_stop = tab_stop == Some(s.name.as_str());
        let gel_col = cap.gel.map(|g| g.color(theme));
        let select_col = theme.select;
        let surf2 = theme.surface_2;
        let changed_col = theme.changed;

        let mut cap_el = div()
            .id(("keycap", idx))
            .role(Role::Button)
            .aria_label(aria)
            .focusable()
            .tab_stop(is_tab_stop)
            .absolute()
            .left(px(kx))
            .top(px(ky))
            .w(px(kw))
            .h(px(kh))
            .rounded(px(RADIUS_SM))
            .bg(theme.cap_skirt)
            .border_1()
            .border_color(if is_selected { select_col } else { theme.cap_edge })
            .when(is_selected, |el| el.border_2().border_color(select_col))
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .hover(move |h| h.bg(surf2))
            .focus_visible(move |f| f.border_2().border_color(select_col))
            .on_click(move |_, w, cx| cb_s(name_click.clone(), w, cx))
            .on_key_down(move |ev: &KeyDownEvent, w, cx| match ev.keystroke.key.as_str() {
                "left" => {
                    if let Some(t) = &neighbors[0] {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "right" => {
                    if let Some(t) = &neighbors[1] {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "up" => {
                    if let Some(t) = &neighbors[2] {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "down" => {
                    if let Some(t) = &neighbors[3] {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "home" => {
                    if let Some(t) = &first_n {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "end" => {
                    if let Some(t) = &last_n {
                        cx.stop_propagation();
                        cb_f(t.clone(), w, cx);
                    }
                }
                "enter" | "space" => {
                    cx.stop_propagation();
                    cb_sk(name_key.clone(), w, cx);
                }
                _ => {}
            });

        // Keycap top face set back slightly above skirt; apply oklab tonal shading when requested.
        let top_bg = match cap.tone {
            Some(t) => oklab_mix(theme.cap, theme.ink, t.clamp(0.0, 1.0) * 0.14),
            None => theme.cap,
        };
        cap_el = cap_el.child(
            div().absolute().left(px(2.0)).right(px(2.0)).top(px(1.5)).bottom(px(3.5)).rounded(px(3.5)).bg(top_bg),
        );

        if let Some(gc) = gel_col {
            cap_el = cap_el.child(div().absolute().top(px(0.0)).left(px(0.0)).right(px(0.0)).h(px(3.5)).bg(gc));
        }

        if cap.changed {
            cap_el = cap_el.child(
                div()
                    .absolute()
                    .top(px(if gel_col.is_some() { 5.0 } else { 3.5 }))
                    .right(px(3.5))
                    .w(px(5.0))
                    .h(px(5.0))
                    .rounded_full()
                    .bg(changed_col),
            );
        }

        let mut inner =
            div().relative().w(relative(1.0)).flex().flex_col().items_center().justify_center().pb(px(2.0)).child(
                div()
                    .text_size(px((scale * 0.27).clamp(10.0, 14.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink)
                    .child(legend),
            );
        if show_sub && let Some(sub) = &cap.sub {
            inner = inner.child(
                div()
                    .text_size(px((scale * 0.18).clamp(8.5, 10.5)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.ink_3)
                    .child(sub.clone()),
            );
        }
        cap_el = cap_el.child(inner);
        root = root.child(cap_el);
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, x: f32, y: f32) -> Shape {
        Shape { name: name.into(), row: 0, col: 0, x, y, w: 1.0, h: 1.0, is_key: true }
    }

    #[test]
    fn roving_2d_neighbor_search_finds_cardinal_keys() {
        let q = mk("Q", 1.5, 1.0);
        let w = mk("W", 2.5, 1.0);
        let e = mk("E", 3.5, 1.0);
        let s = mk("S", 2.75, 2.0);
        let keys = [&q, &w, &e, &s];
        assert_eq!(find_neighbor(&keys, &w, NavDir::Left).as_deref(), Some("Q"));
        assert_eq!(find_neighbor(&keys, &w, NavDir::Right).as_deref(), Some("E"));
        assert_eq!(find_neighbor(&keys, &w, NavDir::Down).as_deref(), Some("S"));
        assert_eq!(find_neighbor(&keys, &s, NavDir::Up).as_deref(), Some("W"));
    }
}
