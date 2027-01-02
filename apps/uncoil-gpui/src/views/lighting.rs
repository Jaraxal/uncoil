//! Desk → Lighting view: 60 fps `DeskPreview`, target chips, 11 `EffectSwatch` cards + `Studio`,
//! `GelPicker`, `EffectSettings`, Brightness/Saturation sliders, Undo/Redo.

use gpui::{
    Bounds, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Role, ScrollEvent, Styled,
    Window, canvas, div, prelude::*, px,
};
use std::collections::HashSet;
use std::rc::Rc;
use uncoil_core::config::Config;
use uncoil_core::effect::{Effect, Mask};
use uncoil_core::ipc::OpenRgbDeviceStatus;
use uncoil_core::layout::Desk;

use crate::art::catalog::{
    EFFECT_CATALOG, LightingTarget, drop_zone, effect_for_target, ensure_zone_mut, has_custom_zone, is_zonable,
    marked_set, paint_mask, switch_effect_kind,
};
use crate::battery::short_name;
use crate::canvas::desk_preview::{
    DeskViewport, MarqueeMode, SelectionTool, apply_arrange_move, apply_marquee_lights, build_desk_snapshot, hit_desk,
    hit_device_box, paint_desk, shapes_in_rect,
};
use crate::canvas::effect_swatch::effect_swatch_canvas;
use crate::components::effect_settings::effect_settings_panel;
use crate::components::primitives::{
    PersistenceScope, field_label, hint_text, page_title, quiet_button, scope_badge, section_card, section_title,
    slider_row,
};
use crate::theme::{RADIUS_LG, RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};
use crate::tray::{default_effect, kind_of};

pub struct LightingViewState {
    pub target: LightingTarget,
    pub hovered_effect: Option<&'static str>,
    pub selected_color_slot: usize,
}

impl Default for LightingViewState {
    fn default() -> Self {
        Self { target: LightingTarget::Desk, hovered_effect: None, selected_color_slot: 0 }
    }
}

pub enum LightingAction {
    SetTarget(LightingTarget),
    OpenStudio,
    HoverEffect(Option<&'static str>),
    SelectEffectKind(&'static str),
    SelectColorSlot(usize),
    UpdateEffect(Effect, Option<&'static str>),
    DropZone(LightingTarget),
    SetBrightness(f32),
    SetSaturation(f32),
    Undo,
    Redo,
    TogglePause,
    ToggleArrange,
    ResetArrangement,
    ZoomBy(f32),
    Fit,
    TriggerTypingBurst,
    SetAudioLevel(f32),
    ResetAudioAuto,
    SetWheelCenter(Option<[f32; 2]>),
    PickLight(String, String, bool),
    MarqueeLights(Vec<(String, String)>, MarqueeMode),
    TogglePickMode,
    ArrangeMove(String, f32, f32, bool),
    SimulateKeyPress(f32, f32),
    ViewportChanged,
}

pub type LightingHandler = Rc<dyn Fn(LightingAction, &mut Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
pub fn render_desk_preview_box(
    id_prefix: &'static str,
    desk: Rc<Desk>,
    config: &Config,
    effect_override: Option<&Effect>,
    viewport: &DeskViewport,
    connected: &HashSet<String>,
    chosen: &HashSet<String>,
    marked: &HashSet<String>,
    wheel_center: Option<[f32; 2]>,
    reduced_motion: bool,
    pick_mode: bool,
    theme: &SwatchTheme,
    on_action: LightingHandler,
    vp_mut: Rc<std::cell::RefCell<DeskViewport>>,
) -> gpui::Div {
    let snap = build_desk_snapshot(
        &desk,
        config,
        effect_override,
        viewport,
        connected,
        chosen,
        marked,
        wheel_center,
        reduced_motion,
    );
    let bounds_desk = snap.bounds.clone();
    let zoom_pct = format!("{:.0}%", (viewport.zoom * 100.0).round());
    let uses_keys = effect_override.unwrap_or(&config.effect).uses_keys();
    let uses_audio = effect_override.unwrap_or(&config.effect).uses_audio();
    let paused_now = viewport.paused || reduced_motion;

    let a_pause = on_action.clone();
    let a_arr = on_action.clone();
    let a_rst = on_action.clone();
    let a_zm = on_action.clone();
    let a_zp = on_action.clone();
    let a_fit = on_action.clone();
    let a_type = on_action.clone();
    let a_aud = on_action.clone();
    let a_aud_auto = on_action.clone();
    let canvas_bg = theme.ground;
    let display_audio = if !viewport.paused && !reduced_motion && !viewport.audio_manual {
        crate::canvas::desk_preview::audio_at(viewport.sim_t)
    } else {
        viewport.audio_level
    };

    let toolbar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    quiet_button(
                        (id_prefix, 10usize),
                        if paused_now { "Play" } else { "Pause" },
                        reduced_motion,
                        theme,
                    )
                    .h(px(28.0))
                    .px(px(10.0))
                    .on_click(move |_, w, cx| a_pause(LightingAction::TogglePause, w, cx)),
                )
                .child(
                    quiet_button(
                        (id_prefix, 11usize),
                        if viewport.arranging { "Done arranging" } else { "Arrange" },
                        false,
                        theme,
                    )
                    .h(px(28.0))
                    .px(px(10.0))
                    .when(viewport.arranging, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| a_arr(LightingAction::ToggleArrange, w, cx)),
                )
                .when(!config.desk.is_empty(), |s| {
                    s.child(
                        quiet_button((id_prefix, 12usize), "Reset arrangement", false, theme)
                            .h(px(28.0))
                            .px(px(10.0))
                            .on_click(move |_, w, cx| a_rst(LightingAction::ResetArrangement, w, cx)),
                    )
                })
                .when(uses_keys, |s| {
                    s.child(
                        quiet_button((id_prefix, 13usize), "Simulate typing", false, theme)
                            .h(px(28.0))
                            .px(px(10.0))
                            .on_click(move |_, w, cx| a_type(LightingAction::TriggerTypingBurst, w, cx)),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    quiet_button((id_prefix, 14usize), "−", false, theme)
                        .aria_label("Zoom out")
                        .w(px(28.0))
                        .h(px(28.0))
                        .px(px(0.0))
                        .on_click(move |_, w, cx| a_zm(LightingAction::ZoomBy(1.0 / 1.25), w, cx)),
                )
                .child(
                    div()
                        .min_w(px(42.0))
                        .flex()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(theme.ink_2)
                        .child(zoom_pct),
                )
                .child(
                    quiet_button((id_prefix, 15usize), "+", false, theme)
                        .aria_label("Zoom in")
                        .w(px(28.0))
                        .h(px(28.0))
                        .px(px(0.0))
                        .on_click(move |_, w, cx| a_zp(LightingAction::ZoomBy(1.25), w, cx)),
                )
                .child(
                    quiet_button((id_prefix, 16usize), "Fit", false, theme)
                        .h(px(28.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_fit(LightingAction::Fit, w, cx)),
                ),
        );

    let desk_for_down = desk.clone();
    let desk_for_move = desk.clone();
    let desk_for_up = desk.clone();
    let b_down = bounds_desk.clone();
    let b_move = bounds_desk.clone();
    let b_scroll = bounds_desk;
    let vp_down = vp_mut.clone();
    let vp_move = vp_mut.clone();
    let vp_up = vp_mut.clone();
    let vp_scroll = vp_mut.clone();
    let vp_paint = vp_mut;
    let a_down = on_action.clone();
    let a_move = on_action.clone();
    let a_up = on_action.clone();
    let a_scroll = on_action;
    let arranging = viewport.arranging;
    let wheel_active = wheel_center;
    let active_tool = viewport.tool;
    let marked_for_down = marked.clone();

    let preview_surface = div()
        .id((id_prefix, 20usize))
        .role(Role::Group)
        .aria_label("Desk lighting preview")
        .w_full()
        .h(px(330.0))
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .border_1()
        .border_color(theme.seam)
        .on_scroll(move |ev: &ScrollEvent, w, cx| {
            if ev.modifiers.control || ev.modifiers.platform {
                let mut vp = vp_scroll.borrow_mut();
                let dy = f32::from(ev.delta.pixel_delta(px(16.0)).y);
                let factor = (-dy * 0.004).exp();
                let lx = f32::from(ev.position.x - vp.last_bounds.origin.x);
                let ly = f32::from(ev.position.y - vp.last_bounds.origin.y);
                let next_zoom = vp.zoom * factor;
                vp.zoom_at(lx, ly, next_zoom);
                let _ = &b_scroll;
                cx.stop_propagation();
                a_scroll(LightingAction::ViewportChanged, w, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
            if ev.click_count >= 2 {
                vp_down.borrow_mut().fit();
                a_down(LightingAction::Fit, w, cx);
                return;
            }
            let mut vp = vp_down.borrow_mut();
            let lx = f32::from(ev.position.x - vp.last_bounds.origin.x);
            let ly = f32::from(ev.position.y - vp.last_bounds.origin.y);
            let cw = f32::from(vp.last_bounds.size.width).max(1.0);
            let ch = f32::from(vp.last_bounds.size.height).max(1.0);
            let (dx, dy) = vp.screen_to_desk(lx, ly, cw, ch, &b_down);

            // Check wheel crosshair first
            if let Some([wx, wy]) = wheel_active {
                let (wsx, wsy) = vp.desk_to_screen(wx, wy, cw, ch, &b_down);
                if (lx - wsx).hypot(ly - wsy) <= 14.0 {
                    vp.drag_wheel = true;
                    return;
                }
            }

            if arranging {
                if let Some(dev_id) = hit_device_box(&desk_for_down, dx, dy) {
                    vp.drag_arrange = Some((dev_id, dx, dy, 0.0, 0.0));
                } else {
                    vp.drag_pan = Some((lx, ly, vp.pan_x, vp.pan_y));
                }
                return;
            }

            if pick_mode {
                if active_tool == SelectionTool::Marquee {
                    vp.drag_marquee = Some((dx, dy, dx, dy));
                    drop(vp);
                    a_down(LightingAction::ViewportChanged, w, cx);
                    return;
                }
                if let Some(hit) = hit_desk(&desk_for_down, dx, dy)
                    && !hit.shape.is_empty()
                {
                    let key = format!("{}/{}", hit.device_id, hit.shape);
                    let add = if ev.modifiers.alt {
                        false
                    } else if ev.modifiers.shift {
                        true
                    } else {
                        !marked_for_down.contains(&key)
                    };
                    vp.picking = true;
                    vp.pick_add = add;
                    vp.last_picked = Some(key);
                    drop(vp);
                    a_down(LightingAction::PickLight(hit.device_id, hit.shape, add), w, cx);
                } else {
                    vp.drag_pan = Some((lx, ly, vp.pan_x, vp.pan_y));
                }
                return;
            }

            if uses_keys && let Some(hit) = hit_desk(&desk_for_down, dx, dy) {
                drop(vp);
                a_down(LightingAction::SimulateKeyPress(hit.x, hit.y), w, cx);
                return;
            }

            if let Some(hit) = hit_desk(&desk_for_down, dx, dy) {
                drop(vp);
                a_down(LightingAction::SetTarget(LightingTarget::Device(hit.device_id)), w, cx);
            } else {
                vp.drag_pan = Some((lx, ly, vp.pan_x, vp.pan_y));
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, w, cx| {
            let mut vp = vp_move.borrow_mut();
            let lx = f32::from(ev.position.x - vp.last_bounds.origin.x);
            let ly = f32::from(ev.position.y - vp.last_bounds.origin.y);
            let cw = f32::from(vp.last_bounds.size.width).max(1.0);
            let ch = f32::from(vp.last_bounds.size.height).max(1.0);

            if vp.drag_wheel {
                let (dx, dy) = vp.screen_to_desk(lx, ly, cw, ch, &b_move);
                let step = if ev.modifiers.alt { 20.0 } else { 10.0 };
                let nx = (dx * step).round() / step;
                let ny = (dy * step).round() / step;
                drop(vp);
                a_move(LightingAction::SetWheelCenter(Some([nx, ny])), w, cx);
                return;
            }

            if let Some((ref id, sx, sy, _, _)) = vp.drag_arrange.clone() {
                let (dx, dy) = vp.screen_to_desk(lx, ly, cw, ch, &b_move);
                vp.drag_arrange = Some((id.clone(), sx, sy, dx - sx, dy - sy));
                drop(vp);
                a_move(LightingAction::ViewportChanged, w, cx);
                return;
            }

            if let Some((sx, sy, _, _)) = vp.drag_marquee {
                let (dx, dy) = vp.screen_to_desk(lx, ly, cw, ch, &b_move);
                vp.drag_marquee = Some((sx, sy, dx, dy));
                drop(vp);
                a_move(LightingAction::ViewportChanged, w, cx);
                return;
            }

            if let Some((sx, sy, px0, py0)) = vp.drag_pan {
                vp.pan_x = px0 + (lx - sx);
                vp.pan_y = py0 + (ly - sy);
                drop(vp);
                a_move(LightingAction::ViewportChanged, w, cx);
                return;
            }

            if vp.picking {
                let (dx, dy) = vp.screen_to_desk(lx, ly, cw, ch, &b_move);
                if let Some(hit) = hit_desk(&desk_for_move, dx, dy)
                    && !hit.shape.is_empty()
                {
                    let key = format!("{}/{}", hit.device_id, hit.shape);
                    if vp.last_picked.as_deref() != Some(key.as_str()) {
                        vp.last_picked = Some(key);
                        let add = vp.pick_add;
                        drop(vp);
                        a_move(LightingAction::PickLight(hit.device_id, hit.shape, add), w, cx);
                    }
                }
            }
        })
        .on_mouse_up(MouseButton::Left, move |ev, w, cx| {
            let mut vp = vp_up.borrow_mut();
            vp.drag_pan = None;
            vp.drag_wheel = false;
            vp.picking = false;
            vp.last_picked = None;
            if let Some((mx0, my0, mx1, my1)) = vp.drag_marquee.take() {
                let found = shapes_in_rect(&desk_for_up, mx0, my0, mx1, my1);
                let mode = if ev.modifiers.alt {
                    MarqueeMode::Subtract
                } else if ev.modifiers.shift {
                    MarqueeMode::Add
                } else {
                    MarqueeMode::Replace
                };
                drop(vp);
                a_up(LightingAction::MarqueeLights(found, mode), w, cx);
                return;
            }
            if let Some((id, _, _, dx, dy)) = vp.drag_arrange.take()
                && (dx.abs() > 0.05 || dy.abs() > 0.05)
            {
                let fine = ev.modifiers.alt;
                drop(vp);
                a_up(LightingAction::ArrangeMove(id, dx, dy, fine), w, cx);
            }
        })
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, _w, _cx| {
                    vp_paint.borrow_mut().last_bounds = bounds;
                },
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
                    paint_desk(bounds, &snap, canvas_bg, window);
                },
            )
            .size_full(),
        );

    div().flex().flex_col().gap(px(8.0)).child(toolbar).child(preview_surface).when(uses_audio, |s| {
        s.child(
            div()
                .flex()
                .items_end()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(0.0)).child(slider_row(
                    (id_prefix, 30usize),
                    "Simulated audio level",
                    format!("{:.0}%", (display_audio * 100.0).round()),
                    0.0,
                    1.0,
                    0.05,
                    display_audio,
                    Some(("Quiet", "Peak")),
                    false,
                    theme,
                    move |v, w, cx| a_aud(LightingAction::SetAudioLevel(v), w, cx),
                )))
                .when(viewport.audio_manual, |row| {
                    row.child(
                        quiet_button((id_prefix, 31usize), "Auto", false, theme)
                            .h(px(28.0))
                            .px(px(10.0))
                            .flex_shrink_0()
                            .on_click(move |_, w, cx| a_aud_auto(LightingAction::ResetAudioAuto, w, cx)),
                    )
                }),
        )
    })
}

pub fn apply_lighting_action(
    state: &mut LightingViewState,
    config: &mut Config,
    desk: &Desk,
    viewport: &mut DeskViewport,
    action: LightingAction,
    device_name: impl Fn(&str) -> String,
    mut record: impl FnMut(Option<&'static str>),
) -> bool {
    match action {
        LightingAction::SetTarget(t) => {
            state.target = t;
            state.selected_color_slot = 0;
            false
        }
        LightingAction::TogglePickMode => {
            state.target =
                if state.target == LightingTarget::Lights { LightingTarget::Desk } else { LightingTarget::Lights };
            state.selected_color_slot = 0;
            false
        }
        LightingAction::HoverEffect(k) => {
            state.hovered_effect = k;
            false
        }
        LightingAction::SelectColorSlot(slot) => {
            state.selected_color_slot = slot;
            false
        }
        LightingAction::SelectEffectKind(kind) => {
            record(None);
            state.selected_color_slot = 0;
            if let Some(fx) = ensure_zone_mut(config, &state.target, device_name) {
                switch_effect_kind(fx, kind);
            }
            true
        }
        LightingAction::UpdateEffect(next, coalesce) => {
            record(coalesce);
            if let Some(fx) = ensure_zone_mut(config, &state.target, device_name) {
                *fx = next;
            }
            true
        }
        LightingAction::DropZone(t) => {
            record(None);
            state.selected_color_slot = 0;
            drop_zone(config, &t);
            false
        }
        LightingAction::SetBrightness(v) => {
            record(Some("brightness"));
            config.brightness = v.clamp(0.0, 1.0);
            true
        }
        LightingAction::SetSaturation(v) => {
            record(Some("saturation"));
            config.saturation = v.clamp(0.0, 1.0);
            true
        }
        LightingAction::TogglePause => {
            viewport.paused = !viewport.paused;
            false
        }
        LightingAction::ToggleArrange => {
            viewport.arranging = !viewport.arranging;
            false
        }
        LightingAction::ResetArrangement => {
            if !config.desk.is_empty() {
                record(None);
                config.desk.clear();
                true
            } else {
                false
            }
        }
        LightingAction::ZoomBy(f) => {
            viewport.zoom_by(f);
            false
        }
        LightingAction::Fit => {
            viewport.fit();
            false
        }
        LightingAction::TriggerTypingBurst => {
            viewport.trigger_typing_burst(desk);
            false
        }
        LightingAction::SetAudioLevel(v) => {
            viewport.audio_level = v.clamp(0.0, 1.0);
            viewport.audio_manual = true;
            false
        }
        LightingAction::ResetAudioAuto => {
            viewport.audio_manual = false;
            false
        }
        LightingAction::SetWheelCenter(center) => {
            record(Some("wheel-center"));
            let fx = ensure_zone_mut(config, &state.target, device_name);
            if let Some(Effect::Wheel { period_s, reverse, .. }) = fx {
                *fx.unwrap() = Effect::Wheel { period_s: *period_s, reverse: *reverse, center };
            } else if let Some(Effect::Wheel { period_s, reverse, .. }) = match &mut config.effect {
                Effect::Studio { layers } => layers.first_mut().map(|l| &mut l.effect),
                e => Some(e),
            } {
                let p = *period_s;
                let r = *reverse;
                let slot = match &mut config.effect {
                    Effect::Studio { layers } => &mut layers[0].effect,
                    e => e,
                };
                *slot = Effect::Wheel { period_s: p, reverse: r, center };
            }
            true
        }
        LightingAction::PickLight(dev_id, shape, add) => {
            record(Some("pick-light"));
            let _ = ensure_zone_mut(config, &LightingTarget::Lights, device_name);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(layer) =
                    layers.iter_mut().skip(1).find(|l| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
            {
                layer.mask = paint_mask(&layer.mask, (dev_id, shape), add);
            }
            true
        }
        LightingAction::MarqueeLights(found, mode) => {
            record(None);
            let _ = ensure_zone_mut(config, &LightingTarget::Lights, device_name);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(layer) =
                    layers.iter_mut().skip(1).find(|l| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
            {
                layer.mask = apply_marquee_lights(&layer.mask, &found, mode);
            }
            true
        }
        LightingAction::ArrangeMove(id, dx, dy, fine) => {
            record(None);
            apply_arrange_move(config, desk, &id, dx, dy, fine);
            true
        }
        LightingAction::SimulateKeyPress(x, y) => {
            viewport.presses.push(uncoil_core::effect::Press { x, y, t: viewport.sim_t });
            false
        }
        LightingAction::OpenStudio | LightingAction::Undo | LightingAction::Redo | LightingAction::ViewportChanged => {
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_lighting_view(
    state: &LightingViewState,
    config: &Config,
    desk: Rc<Desk>,
    viewport: &DeskViewport,
    vp_ref: Rc<std::cell::RefCell<DeskViewport>>,
    connected: &HashSet<String>,
    _external: &[OpenRgbDeviceStatus],
    reduced_motion: bool,
    can_undo: bool,
    can_redo: bool,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: LightingHandler,
) -> gpui::Div {
    let active_effect = effect_for_target(config, &state.target);
    let active_kind = kind_of(&active_effect).unwrap_or_default();
    let chosen: HashSet<String> = match &state.target {
        LightingTarget::Device(id) => HashSet::from([id.clone()]),
        _ => HashSet::new(),
    };
    let marked: HashSet<String> = match (&state.target, &config.effect) {
        (LightingTarget::Lights, Effect::Studio { layers }) => layers
            .iter()
            .skip(1)
            .find(|l| matches!(l.mask, Mask::Lights { .. } | Mask::Keys { .. }))
            .map(|l| marked_set(&l.mask))
            .unwrap_or_default(),
        _ => HashSet::new(),
    };
    let wheel_center = match &active_effect {
        Effect::Wheel { center, .. } => Some(DeskViewport::effective_wheel_center(&desk, *center)),
        _ => None,
    };

    // Title row + undo/redo
    let a_undo = on_action.clone();
    let a_redo = on_action.clone();
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(page_title("Lighting", theme))
                .child(scope_badge(PersistenceScope::Computer, theme)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    quiet_button("lighting-undo", "Undo", !can_undo, theme)
                        .h(px(30.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_undo(LightingAction::Undo, w, cx)),
                )
                .child(
                    quiet_button("lighting-redo", "Redo", !can_redo, theme)
                        .h(px(30.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_redo(LightingAction::Redo, w, cx)),
                ),
        );

    // Target chips row
    let mut targets_row = div().w_full().min_w(px(0.0)).flex().flex_wrap().items_center().gap(px(6.0));
    let a_desk = on_action.clone();
    let desk_on = state.target == LightingTarget::Desk;
    targets_row = targets_row.child(
        quiet_button("target-desk", "Whole desk", false, theme)
            .h(px(30.0))
            .px(px(12.0))
            .when(desk_on, |s| s.border_color(theme.select).bg(theme.surface_2))
            .on_click(move |_, w, cx| a_desk(LightingAction::SetTarget(LightingTarget::Desk), w, cx)),
    );
    for (idx, (_, dev)) in desk.devices.iter().enumerate() {
        if dev.id.starts_with("openrgb:") {
            continue;
        }
        let dev_id = dev.id.clone();
        let is_on = state.target == LightingTarget::Device(dev_id.clone());
        let has_zone = has_custom_zone(config, &LightingTarget::Device(dev_id.clone()));
        let a_dev = on_action.clone();
        let label = format!("{}{}", short_name(&dev.name), if has_zone { " •" } else { "" });
        targets_row = targets_row.child(
            quiet_button(("target-dev", idx), label, false, theme)
                .h(px(30.0))
                .px(px(12.0))
                .max_w(px(240.0))
                .min_w(px(0.0))
                .overflow_hidden()
                .when(is_on, |s| s.border_color(theme.select).bg(theme.surface_2))
                .on_click(move |_, w, cx| {
                    a_dev(LightingAction::SetTarget(LightingTarget::Device(dev_id.clone())), w, cx)
                }),
        );
    }
    let pick_on = state.target == LightingTarget::Lights;
    let a_pick = on_action.clone();
    targets_row = targets_row.child(
        quiet_button("target-lights", "Pick lights", false, theme)
            .h(px(30.0))
            .px(px(12.0))
            .when(pick_on, |s| s.border_color(theme.select).bg(theme.surface_2))
            .on_click(move |_, w, cx| a_pick(LightingAction::TogglePickMode, w, cx)),
    );

    // Effect swatch grid (11 effects + Studio card)
    let mut cards = div().flex().flex_row().flex_wrap().gap(px(10.0));
    for (idx, meta) in EFFECT_CATALOG.iter().enumerate() {
        let selected = active_kind == meta.kind;
        let hovered = state.hovered_effect == Some(meta.kind);
        let swatch_fx = if selected { active_effect.clone() } else { default_effect(meta.kind).unwrap_or(Effect::Off) };
        let a_sel = on_action.clone();
        let a_hov = on_action.clone();
        let kind = meta.kind;
        let surf = theme.surface;
        let surf2 = theme.surface_2;
        let seam = theme.seam;
        let select = theme.select;
        cards = cards.child(
            div()
                .id(("fx-card", idx))
                .role(Role::Button)
                .aria_label(format!("{}: {}", meta.label, meta.note))
                .focusable()
                .tab_stop(true)
                .w(px(164.0))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(if selected { select } else { seam })
                .when(selected, |s| s.border_2().border_color(select))
                .bg(surf)
                .hover(move |h| h.bg(surf2))
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_hover(move |is_in, w, cx| {
                    a_hov(LightingAction::HoverEffect(if *is_in { Some(kind) } else { None }), w, cx);
                })
                .on_click(move |_, w, cx| a_sel(LightingAction::SelectEffectKind(kind), w, cx))
                .child(
                    div().w_full().h(px(56.0)).rounded(px(RADIUS_MD)).overflow_hidden().child(
                        effect_swatch_canvas(
                            swatch_fx,
                            selected || hovered,
                            viewport.paused,
                            reduced_motion,
                            viewport.sim_t,
                        )
                        .size_full(),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.ink)
                                .child(meta.label),
                        )
                        .child(div().text_size(px(11.5)).text_color(theme.ink_3).child(meta.note)),
                ),
        );
    }

    // Studio card
    let a_studio = on_action.clone();
    let studio_active = matches!(config.effect, Effect::Studio { .. }) && !is_zonable(config);
    cards = cards.child(
        div()
            .id("fx-card-studio")
            .role(Role::Button)
            .aria_label("Studio: layer effects across devices and picked lights")
            .focusable()
            .tab_stop(true)
            .w(px(164.0))
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(if studio_active { theme.select } else { theme.seam })
            .bg(theme.surface)
            .hover({
                let s2 = theme.surface_2;
                move |h| h.bg(s2)
            })
            .on_click(move |_, w, cx| a_studio(LightingAction::OpenStudio, w, cx))
            .child(
                div()
                    .w_full()
                    .h(px(56.0))
                    .rounded(px(RADIUS_MD))
                    .bg(theme.surface_2)
                    .border_1()
                    .border_color(theme.seam)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink_2)
                    .child("Layers"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink)
                            .child("Studio"),
                    )
                    .child(div().text_size(px(11.5)).text_color(theme.ink_3).child("Stack effects and masks")),
            ),
    );

    let stage = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(render_desk_preview_box(
            "lighting-desk",
            desk.clone(),
            config,
            None,
            viewport,
            connected,
            &chosen,
            &marked,
            wheel_center,
            reduced_motion,
            pick_on,
            theme,
            on_action.clone(),
            vp_ref,
        ))
        .when(pick_on, |s| {
            s.child(hint_text(
                "Click or drag across keys and LEDs to paint picked lights. Hold Alt while dragging to remove.",
                theme,
            ))
        })
        .when(!is_zonable(config), |s| {
            s.child(hint_text(
                "This desk uses a custom Studio composition. Open Studio to edit individual layers.",
                theme,
            ))
        })
        .child(targets_row)
        .child(cards);

    // Details panel (right rail, stacks under stage below 900px)
    let target_title = match &state.target {
        LightingTarget::Desk => "Whole desk".to_string(),
        LightingTarget::Lights => "Picked lights".to_string(),
        LightingTarget::Device(id) => desk
            .devices
            .iter()
            .find(|(_, d)| &d.id == id)
            .map(|(_, d)| format!("On {}", short_name(&d.name)))
            .unwrap_or_else(|| "Device".into()),
    };
    let a_drop = on_action.clone();
    let drop_target = state.target.clone();
    let a_fx = on_action.clone();
    let a_slot = on_action.clone();
    let a_br = on_action.clone();
    let a_sat = on_action;
    let has_own = has_custom_zone(config, &state.target);

    let panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(310.0)))
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(section_title(target_title, theme))
                .when(has_own, |s| {
                    s.child(
                        quiet_button("zone-reset", "Use the desk's effect", false, theme)
                            .h(px(26.0))
                            .px(px(8.0))
                            .on_click(move |_, w, cx| a_drop(LightingAction::DropZone(drop_target.clone()), w, cx)),
                    )
                }),
        )
        .child(effect_settings_panel(
            &active_effect,
            state.selected_color_slot,
            theme,
            move |next, w, cx| {
                a_fx(LightingAction::UpdateEffect(next, Some("fx-param")), w, cx);
            },
            move |slot, w, cx| {
                a_slot(LightingAction::SelectColorSlot(slot), w, cx);
            },
        ))
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.seam)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(field_label("Whole desk output", theme))
                .child(slider_row(
                    "desk-brightness",
                    "Brightness",
                    format!("{:.0}%", (config.brightness * 100.0).round()),
                    0.0,
                    1.0,
                    0.05,
                    config.brightness,
                    Some(("Off", "100%")),
                    false,
                    theme,
                    move |v, w, cx| a_br(LightingAction::SetBrightness(v), w, cx),
                ))
                .child(slider_row(
                    "desk-saturation",
                    "Saturation",
                    format!("{:.0}%", (config.saturation * 100.0).round()),
                    0.0,
                    1.0,
                    0.05,
                    config.saturation,
                    Some(("White", "Vivid")),
                    false,
                    theme,
                    move |v, w, cx| a_sat(LightingAction::SetSaturation(v), w, cx),
                )),
        );

    let layout_body = if viewport_w < STACK_BREAKPOINT {
        div().flex().flex_col().gap(px(16.0)).child(stage).child(panel)
    } else {
        div().flex().flex_row().items_start().gap(px(18.0)).child(stage).child(panel)
    };

    div().flex().flex_col().gap(px(16.0)).child(header).child(layout_body)
}
