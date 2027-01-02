//! Interactive traced mouse diagram using `MouseArt` + `PathBuilder` + polygon hit-testing,
//! paired with an accessible button list so keyboard and screen-reader users can select every button.

use gpui::{
    BorderStyle, Bounds, FontWeight, MouseButton, MouseDownEvent, ParentElement, Pixels, Role, SharedString, Styled,
    Window, canvas, div, point, prelude::*, px,
};
use std::collections::HashMap;

use crate::art::mice::{MouseArt, spiral_cmds};
use crate::art::svg_path::{build_fill_path, build_stroke_path, map_point};
use crate::theme::{GelKind, RADIUS_MD, SwatchTheme, oklab_mix};

#[derive(Debug, Clone)]
pub struct MouseButtonRegion {
    pub name: String,
    pub label: String,
    pub gel: Option<GelKind>,
    pub changed: bool,
    pub selected: bool,
}

pub fn mouse_diagram(
    art: &'static MouseArt,
    regions: Vec<MouseButtonRegion>,
    theme: &SwatchTheme,
    on_select: impl Fn(String, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    let cb = std::rc::Rc::new(on_select);
    let region_map: HashMap<String, MouseButtonRegion> = regions.iter().map(|r| (r.name.clone(), r.clone())).collect();
    let region_map_paint = region_map.clone();
    let region_map_hit = region_map;
    let theme_copy = *theme;
    let canvas_w = 340.0f32;
    let scale = (canvas_w / art.view.w).min(420.0 / art.view.h);
    let draw_w = art.view.w * scale;
    let draw_h = art.view.h * scale;
    let cb_canvas = cb.clone();
    let last_bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let last_bounds_paint = last_bounds.clone();

    let mouse_canvas = div()
        .id("mouse-art-hit")
        .w(px(draw_w))
        .h(px(draw_h))
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
            let b = last_bounds.get();
            let lx = f32::from(ev.position.x - b.origin.x);
            let ly = f32::from(ev.position.y - b.origin.y);
            let art_x = art.view.x + lx / scale;
            let art_y = art.view.y + ly / scale;
            if let Some(hit) = art.hit_test(art_x, art_y, |name| region_map_hit.contains_key(name)) {
                cb_canvas(hit.to_string(), w, cx);
            }
        })
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, _w, _cx| {
                    last_bounds_paint.set(bounds);
                },
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
                    let ox = f32::from(bounds.origin.x) - art.view.x * scale;
                    let oy = f32::from(bounds.origin.y) - art.view.y * scale;
                    let map = |mx: f32, my: f32| map_point(mx, my, ox, oy, scale);

                    if let Some(body) = build_fill_path(&art.body_cmds, map) {
                        window.paint_path(body, theme_copy.case);
                    }
                    // Highlight interactive regions
                    let order = [
                        "LEFT_CLICK",
                        "RIGHT_CLICK",
                        "WHEEL_CLICK",
                        "WHEEL_UP",
                        "WHEEL_DOWN",
                        "WHEEL_LEFT",
                        "WHEEL_RIGHT",
                        "SCROLL_MODE",
                        "DPI_BUTTON",
                        "FORWARD",
                        "BACK",
                        "CLUTCH",
                    ];
                    for name in order {
                        let Some(info) = region_map_paint.get(name) else { continue };
                        let Some(cmds) = art.region_cmds.get(name) else { continue };
                        let col = if info.selected {
                            theme_copy.surface_3
                        } else if let Some(g) = info.gel {
                            oklab_mix(theme_copy.shell_top, g.color(&theme_copy), 0.25)
                        } else {
                            theme_copy.shell_top
                        };
                        if let Some(p) = build_fill_path(cmds, map) {
                            window.paint_path(p, col);
                        }
                        if (info.selected || info.gel.is_some())
                            && let Some(stroke) = build_stroke_path(cmds, px(2.0), map)
                        {
                            let sc = if info.selected {
                                theme_copy.select
                            } else {
                                info.gel.expect("checked").color(&theme_copy)
                            };
                            window.paint_path(stroke, sc);
                        }
                    }
                    // Body outline + panel seams
                    if let Some(outline) = build_stroke_path(&art.body_cmds, px(1.5), map) {
                        window.paint_path(outline, theme_copy.seam_line);
                    }
                    for seam in &art.seam_cmds {
                        if let Some(p) = build_stroke_path(seam, px(1.1), map) {
                            window.paint_path(p, theme_copy.seam_line);
                        }
                    }
                    if let Some(well) = build_stroke_path(&art.well_cmds, px(1.1), map) {
                        window.paint_path(well, theme_copy.seam_line);
                    }
                    if let Some(tread) = build_stroke_path(&art.tread_cmds, px(1.2), map) {
                        window.paint_path(tread, theme_copy.seam_line);
                    }
                    let s_ratio = art.body_box.h / 496.0;
                    let spiral_s = 1.7 * s_ratio * scale;
                    let sx = ox + (art.logo[0] - 12.0 * 1.7 * s_ratio) * scale;
                    let sy = oy + (art.logo[1] - 12.0 * 1.7 * s_ratio) * scale;
                    if let Some(sp) = build_stroke_path(spiral_cmds(), px(1.6), |lx, ly| {
                        point(px(sx + lx * spiral_s), px(sy + ly * spiral_s))
                    }) {
                        window.paint_path(sp, theme_copy.ink_3);
                    }
                    let _ = BorderStyle::Solid;
                },
            )
            .size_full(),
        );

    let mut list = div()
        .id("mouse-button-list")
        .role(Role::List)
        .aria_label("Mouse buttons")
        .flex()
        .flex_col()
        .gap(px(4.0))
        .min_w(px(210.0));

    for (idx, r) in regions.into_iter().enumerate() {
        let name = r.name.clone();
        let cb_item = cb.clone();
        let select_col = theme.select;
        let surf = theme.surface;
        let surf2 = theme.surface_2;
        let seam = theme.seam;
        let aria: SharedString =
            if r.changed { format!("{}, changed", r.label).into() } else { r.label.clone().into() };
        list = list.child(
            div()
                .id(("mouse-btn-row", idx))
                .role(Role::Button)
                .aria_label(aria)
                .focusable()
                .tab_stop(true)
                .h(px(32.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(if r.selected { select_col } else { seam })
                .bg(if r.selected { surf2 } else { surf })
                .hover(move |h| h.bg(surf2))
                .focus_visible(move |f| f.border_2().border_color(select_col))
                .on_click(move |_, w, cx| cb_item(name.clone(), w, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .when_some(r.gel, |s, g| {
                            s.child(div().w(px(8.0)).h(px(12.0)).rounded(px(2.0)).bg(g.color(theme)))
                        })
                        .when(r.changed, |s| s.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(theme.changed)))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if r.selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                .text_color(theme.ink)
                                .child(r.label),
                        ),
                )
                .when_some(r.gel, |s, g| s.child(div().text_size(px(11.0)).text_color(theme.ink_3).child(g.label()))),
        );
    }

    div().flex().flex_row().flex_wrap().items_center().justify_center().gap(px(24.0)).child(mouse_canvas).child(list)
}
