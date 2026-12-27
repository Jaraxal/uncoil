//! Native 60 fps `DeskPreview` canvas rendered directly from `uncoil_core::layout::Desk` and
//! `uncoil_core::effect::Effect`. Supports zoom-at-cursor (0.5×–6×), pan, double-click Fit,
//! Play/Pause, Arrange dragging with grid snap, Brush & Marquee light selection, Wheel center
//! crosshair drag & keyboard nudge, and simulated key presses / audio peak.

use std::collections::{HashMap, HashSet};
use uncoil_core::color::Rgb;
use uncoil_core::config::Config;
use uncoil_core::device::{self, DeviceDef, Kind};
use uncoil_core::effect::{Effect, Press};
use uncoil_core::ipc::OpenRgbDeviceStatus;
use uncoil_core::layout::{self, Desk, PlacedDevice, Placement};

use crate::art::catalog::{LightPair, snap_desk};
use crate::art::keyboards::{board_extent, is_strip_led, key_frames, keyboard_art};
use crate::art::mice::{led_roles, mouse_art, spiral_cmds, strip_parts};
use crate::art::svg_path::{build_fill_path, build_polyline_stroke, build_stroke_path, map_point};
use crate::theme::{DeviceFinish, lit_cap_skirt, rgb_to_hsla};

pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 6.0;
pub const STILL_TIME_S: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionTool {
    Brush,
    Marquee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarqueeMode {
    Replace,
    Add,
    Subtract,
}

#[derive(Debug, Clone)]
pub struct DeskBounds {
    pub x0: f32,
    pub y0: f32,
    pub w: f32,
    pub h: f32,
}

impl DeskBounds {
    pub fn from_devices(devices: &[(Kind, PlacedDevice)]) -> Self {
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for (kind, d) in devices {
            let b = device_frame_box(*kind, d);
            x0 = x0.min(b.0);
            y0 = y0.min(b.1);
            x1 = x1.max(b.0 + b.2);
            y1 = y1.max(b.1 + b.3);
        }
        if !x0.is_finite() {
            return Self { x0: 0.0, y0: 0.0, w: 1.0, h: 1.0 };
        }
        let pad = 0.6;
        Self { x0: x0 - pad, y0: y0 - pad, w: (x1 - x0 + pad * 2.0).max(1.0), h: (y1 - y0 + pad * 2.0).max(1.0) }
    }
}

pub fn device_frame_box(kind: Kind, d: &PlacedDevice) -> (f32, f32, f32, f32) {
    if kind == Kind::Keyboard {
        let e = board_extent(d, 0.35);
        return (e.x0, e.y0, e.width(), e.height());
    }
    if kind == Kind::Mouse
        && let Some(art) = mouse_art(&d.id)
    {
        let u = d.h / art.body_box.h;
        let cx = art.body_box.x + art.body_box.w * 0.5;
        let cy = art.body_box.y + art.body_box.h * 0.5;
        return (
            d.x + d.w * 0.5 - (cx - art.view.x) * u,
            d.y + d.h * 0.5 - (cy - art.view.y) * u,
            art.view.w * u,
            art.view.h * u,
        );
    }
    (d.x, d.y, d.w, d.h)
}

#[derive(Debug, Clone, PartialEq)]
struct DeskCacheKey {
    connected: Vec<String>,
    external: Vec<(String, String, u32)>,
    placements: Vec<(String, i32, i32)>,
}

impl DeskCacheKey {
    fn from_state(
        connected: &[String],
        external: &[OpenRgbDeviceStatus],
        desk_cfg: &HashMap<String, Placement>,
    ) -> Self {
        let mut conn = connected.to_vec();
        conn.sort();
        let ext = external.iter().map(|d| (d.id.clone(), d.name.clone(), d.leds)).collect();
        let mut placements: Vec<(String, i32, i32)> = desk_cfg
            .iter()
            .map(|(k, p)| (k.clone(), (p.x * 1000.0).round() as i32, (p.y * 1000.0).round() as i32))
            .collect();
        placements.sort();
        Self { connected: conn, external: ext, placements }
    }
}

/// Cached `uncoil_core::layout::Desk` so per-frame painting never re-parses or re-arranges devices.
pub struct DeskCache {
    key: Option<DeskCacheKey>,
    desk: Option<std::rc::Rc<Desk>>,
    defs: Vec<DeviceDef>,
}

impl Default for DeskCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DeskCache {
    pub fn new() -> Self {
        let defs = if cfg!(test) { device::builtin() } else { device::load_installed().0 };
        Self { key: None, desk: None, defs }
    }

    pub fn get(
        &mut self,
        connected: &[String],
        external: &[OpenRgbDeviceStatus],
        placements: &HashMap<String, Placement>,
    ) -> std::rc::Rc<Desk> {
        let next_key = DeskCacheKey::from_state(connected, external, placements);
        if self.key.as_ref() != Some(&next_key) || self.desk.is_none() {
            let ext_defs: Vec<DeviceDef> =
                external.iter().filter(|d| layout::is_external(&d.id)).map(|d| d.def()).collect();
            let desk = Desk::new(self.defs.iter().chain(&ext_defs), placements, |id| connected.iter().any(|c| c == id));
            self.key = Some(next_key);
            self.desk = Some(std::rc::Rc::new(desk));
        }
        self.desk.as_ref().expect("desk populated").clone()
    }

    pub fn cached_rebuilds_test(&self) -> Option<&Desk> {
        self.desk.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct PreviewHit {
    pub device_id: String,
    pub shape: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct DeskViewport {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub paused: bool,
    pub arranging: bool,
    pub tool: SelectionTool,
    pub presses: Vec<Press>,
    pub audio_level: f32,
    pub audio_manual: bool,
    pub sim_t: f32,
    pub drag_pan: Option<(f32, f32, f32, f32)>,
    pub drag_marquee: Option<(f32, f32, f32, f32)>,
    pub drag_arrange: Option<(String, f32, f32, f32, f32)>,
    pub drag_wheel: bool,
    pub picking: bool,
    pub pick_add: bool,
    pub last_picked: Option<String>,
    pub last_bounds: gpui::Bounds<gpui::Pixels>,
}

impl Default for DeskViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            paused: false,
            arranging: false,
            tool: SelectionTool::Brush,
            presses: Vec::new(),
            audio_level: 0.55,
            audio_manual: false,
            sim_t: STILL_TIME_S,
            drag_pan: None,
            drag_marquee: None,
            drag_arrange: None,
            drag_wheel: false,
            picking: false,
            pick_add: true,
            last_picked: None,
            last_bounds: gpui::Bounds::default(),
        }
    }
}

impl DeskViewport {
    pub fn fit(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn zoom_at(&mut self, local_x: f32, local_y: f32, next_zoom: f32) {
        let z = next_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let k = z / self.zoom;
        self.pan_x = local_x - (local_x - self.pan_x) * k;
        self.pan_y = local_y - (local_y - self.pan_y) * k;
        self.zoom = z;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let cx = f32::from(self.last_bounds.size.width) * 0.5;
        let cy = f32::from(self.last_bounds.size.height) * 0.5;
        self.zoom_at(cx, cy, self.zoom * factor);
    }

    /// Compute `(origin_x, origin_y, px_per_unit)` for mapping desk coords to screen pixels.
    pub fn transform(&self, canvas_w: f32, canvas_h: f32, bounds: &DeskBounds) -> (f32, f32, f32) {
        let base_scale = ((canvas_w / bounds.w).min(canvas_h / bounds.h) * 0.94).max(1.0);
        let base_ox = (canvas_w - bounds.w * base_scale) * 0.5;
        let base_oy = (canvas_h - bounds.h * base_scale) * 0.5;
        let scale = base_scale * self.zoom;
        let ox = self.pan_x + base_ox * self.zoom - bounds.x0 * scale;
        let oy = self.pan_y + base_oy * self.zoom - bounds.y0 * scale;
        (ox, oy, scale)
    }

    pub fn screen_to_desk(
        &self,
        local_x: f32,
        local_y: f32,
        canvas_w: f32,
        canvas_h: f32,
        bounds: &DeskBounds,
    ) -> (f32, f32) {
        let (ox, oy, scale) = self.transform(canvas_w, canvas_h, bounds);
        ((local_x - ox) / scale, (local_y - oy) / scale)
    }

    pub fn desk_to_screen(&self, dx: f32, dy: f32, canvas_w: f32, canvas_h: f32, bounds: &DeskBounds) -> (f32, f32) {
        let (ox, oy, scale) = self.transform(canvas_w, canvas_h, bounds);
        (ox + dx * scale, oy + dy * scale)
    }

    pub fn advance(&mut self, dt_s: f32, reduced_motion: bool) -> bool {
        if self.paused || reduced_motion {
            return false;
        }
        self.sim_t += dt_s.clamp(0.0, 0.1);
        let now = self.sim_t;
        self.presses.retain(|p| now - p.t < 5.0);
        true
    }

    pub fn trigger_typing_burst(&mut self, desk: &Desk) {
        let t = self.sim_t;
        let Some((_, kb)) = desk.devices.iter().find(|(k, _)| *k == Kind::Keyboard) else {
            return;
        };
        let keys: Vec<_> = kb.shapes.iter().filter(|s| s.is_key).collect();
        if keys.is_empty() {
            return;
        }
        for i in 0..4 {
            let idx = (((t * 17.0) as usize) + i * 11) % keys.len();
            let s = keys[idx];
            self.presses.push(Press { x: s.x, y: s.y, t: t - i as f32 * 0.08 });
        }
    }

    pub fn effective_wheel_center(desk: &Desk, custom: Option<[f32; 2]>) -> [f32; 2] {
        if let Some(c) = custom {
            return c;
        }
        desk.devices
            .iter()
            .find(|(k, _)| *k == Kind::Keyboard)
            .map(|(_, d)| [d.x + d.w * 0.5, d.y + d.h * 0.5])
            .unwrap_or([8.1, 3.1])
    }

    pub fn nudge_wheel(desk: &Desk, custom: Option<[f32; 2]>, dx: f32, dy: f32) -> [f32; 2] {
        let [cx, cy] = Self::effective_wheel_center(desk, custom);
        [((cx + dx) * 100.0).round() / 100.0, ((cy + dy) * 100.0).round() / 100.0]
    }
}

/// Hit-test a desk-coordinate point against placed devices and shapes.
pub fn hit_desk(desk: &Desk, x: f32, y: f32) -> Option<PreviewHit> {
    let mut best: Option<(f32, PreviewHit)> = None;
    for (kind, d) in &desk.devices {
        if *kind == Kind::Mousemat || layout::is_external(&d.id) {
            continue;
        }
        for s in &d.shapes {
            let dx = ((x - s.x).abs() - s.w * 0.5).max(0.0);
            let dy = ((y - s.y).abs() - s.h * 0.5).max(0.0);
            let dist = dx.hypot(dy);
            if dist < 1.1 && best.as_ref().is_none_or(|(bd, _)| dist < *bd) {
                best = Some((dist, PreviewHit { device_id: d.id.clone(), shape: s.name.clone(), x: s.x, y: s.y }));
            }
        }
    }
    if let Some((_, hit)) = best {
        return Some(hit);
    }
    for (kind, d) in &desk.devices {
        if *kind != Kind::Mousemat && x >= d.x && x <= d.x + d.w && y >= d.y && y <= d.y + d.h {
            let shape = d.shapes.first().map(|s| s.name.clone()).unwrap_or_default();
            return Some(PreviewHit { device_id: d.id.clone(), shape, x, y });
        }
    }
    for (kind, d) in &desk.devices {
        if *kind == Kind::Mousemat && x >= d.x && x <= d.x + d.w && y >= d.y && y <= d.y + d.h {
            let shape = d.shapes.first().map(|s| s.name.clone()).unwrap_or_else(|| "Edge".into());
            return Some(PreviewHit { device_id: d.id.clone(), shape, x, y });
        }
    }
    None
}

/// Hit-test a desk-coordinate point for Arrange dragging (topmost non-mat device first).
pub fn hit_device_box(desk: &Desk, x: f32, y: f32) -> Option<String> {
    for (kind, d) in desk.devices.iter().filter(|(k, _)| *k != Kind::Mousemat) {
        let (bx, by, bw, bh) = device_frame_box(*kind, d);
        if x >= bx && x <= bx + bw && y >= by && y <= by + bh {
            return Some(d.id.clone());
        }
    }
    for (_kind, d) in desk.devices.iter().filter(|(k, _)| *k == Kind::Mousemat) {
        if x >= d.x && x <= d.x + d.w && y >= d.y && y <= d.y + d.h {
            return Some(d.id.clone());
        }
    }
    None
}

pub struct DeskFrameSnapshot {
    pub devices: Vec<(Kind, PlacedDevice)>,
    pub colors: Vec<Vec<Rgb>>,
    pub bounds: DeskBounds,
    pub away: HashSet<String>,
    pub chosen: HashSet<String>,
    pub marked: HashSet<String>,
    pub wheel_center: Option<[f32; 2]>,
    pub viewport_zoom: f32,
    pub viewport_pan: (f32, f32),
    pub drag_arrange: Option<(String, f32, f32)>,
    pub drag_marquee: Option<(f32, f32, f32, f32)>,
}

/// Synthetic audio peak level matching `preview.svelte.ts:60` for live AudioMeter previews.
pub fn audio_at(t: f32) -> f32 {
    (0.45 + 0.3 * (t * 2.1).sin() + 0.2 * (t * 7.3 + 1.0).sin() + 0.1 * (t * 13.7).sin()).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)]
pub fn build_desk_snapshot(
    desk: &Desk,
    config: &Config,
    effect_override: Option<&Effect>,
    viewport: &DeskViewport,
    connected: &HashSet<String>,
    chosen: &HashSet<String>,
    marked: &HashSet<String>,
    wheel_center: Option<[f32; 2]>,
    reduced_motion: bool,
) -> DeskFrameSnapshot {
    let t = if viewport.paused || reduced_motion { STILL_TIME_S } else { viewport.sim_t };
    let effect = effect_override.unwrap_or(&config.effect);
    let audio =
        if !viewport.paused && !reduced_motion && !viewport.audio_manual { audio_at(t) } else { viewport.audio_level };
    let inputs = desk.inputs(&viewport.presses, audio);
    let frame = effect.at_with(t, config.saturation, config.brightness, &inputs);
    let colors: Vec<Vec<Rgb>> = desk
        .devices
        .iter()
        .map(|(_, dev)| dev.shapes.iter().map(|s| frame.color_led(&dev.id, &s.name, s.x, s.y)).collect())
        .collect();
    let away: HashSet<String> = desk
        .devices
        .iter()
        .filter(|(_, d)| !layout::is_external(&d.id) && !connected.contains(&d.id))
        .map(|(_, d)| d.id.clone())
        .collect();
    let bounds = DeskBounds::from_devices(&desk.devices);
    let drag_arrange = viewport.drag_arrange.as_ref().map(|(id, _, _, dx, dy)| (id.clone(), *dx, *dy));
    DeskFrameSnapshot {
        devices: desk.devices.clone(),
        colors,
        bounds,
        away,
        chosen: chosen.clone(),
        marked: marked.clone(),
        wheel_center,
        viewport_zoom: viewport.zoom,
        viewport_pan: (viewport.pan_x, viewport.pan_y),
        drag_arrange,
        drag_marquee: viewport.drag_marquee,
    }
}

pub fn paint_desk(
    bounds: gpui::Bounds<gpui::Pixels>,
    snap: &DeskFrameSnapshot,
    canvas_bg: gpui::Hsla,
    window: &mut gpui::Window,
) {
    use gpui::{fill, point, px, quad, rgba, size};
    let finish = DeviceFinish::constant();
    let cw = f32::from(bounds.size.width);
    let ch = f32::from(bounds.size.height);
    if cw <= 2.0 || ch <= 2.0 {
        return;
    }

    let origin_x = f32::from(bounds.origin.x);
    let origin_y = f32::from(bounds.origin.y);

    // Paint page ground directly behind devices (matching DeskPreview.svelte).
    window.paint_quad(fill(bounds, canvas_bg).corner_radii(px(8.0)));

    let base_scale = ((cw / snap.bounds.w).min(ch / snap.bounds.h) * 0.94).max(1.0);
    let base_ox = (cw - snap.bounds.w * base_scale) * 0.5;
    let base_oy = (ch - snap.bounds.h * base_scale) * 0.5;
    let scale = base_scale * snap.viewport_zoom;
    let ox = origin_x + snap.viewport_pan.0 + base_ox * snap.viewport_zoom - snap.bounds.x0 * scale;
    let oy = origin_y + snap.viewport_pan.1 + base_oy * snap.viewport_zoom - snap.bounds.y0 * scale;

    // Draw mats first, then keyboards, mice, and others.
    let mut order: Vec<usize> = (0..snap.devices.len()).collect();
    order.sort_by_key(|&i| match snap.devices[i].0 {
        Kind::Mousemat => 0,
        Kind::Keyboard => 1,
        Kind::Mouse => 2,
        _ => 3,
    });

    for idx in order {
        let (kind, dev) = &snap.devices[idx];
        let colors = &snap.colors[idx];
        let alpha = if snap.away.contains(&dev.id) { 0.42 } else { 1.0 };
        let (sx, sy) = match &snap.drag_arrange {
            Some((id, dx, dy)) if id == &dev.id => (*dx, *dy),
            _ => (0.0, 0.0),
        };
        let dox = ox + sx * scale;
        let doy = oy + sy * scale;

        let color_of = |shape_idx: usize| -> gpui::Hsla {
            let c = colors.get(shape_idx).copied().unwrap_or(Rgb(0, 0, 0));
            if c == Rgb(0, 0, 0) { finish.led_off.opacity(alpha) } else { rgb_to_hsla(c).opacity(alpha) }
        };

        match kind {
            Kind::Mousemat => {
                let r = (dev.h * 0.06).min(0.6) * scale;
                let mat_rect = gpui::Bounds {
                    origin: point(px(dox + dev.x * scale), px(doy + dev.y * scale)),
                    size: size(px(dev.w * scale), px(dev.h * scale)),
                };
                // Cable hub at back left
                let hub_rect = gpui::Bounds {
                    origin: point(px(dox + (dev.x + 1.1) * scale), px(doy + (dev.y - 0.24) * scale)),
                    size: size(px(1.5 * scale), px(0.5 * scale)),
                };
                window.paint_quad(quad(
                    hub_rect,
                    px(0.16 * scale),
                    finish.shell_top.opacity(alpha),
                    px(1.0),
                    finish.case_edge,
                    border_color_kind(),
                ));
                window.paint_quad(fill(mat_rect, finish.cloth.opacity(alpha)).corner_radii(px(r)));
                let e = (0.18 * scale).max(2.0);
                let edge_col = color_of(0);
                window.paint_quad(quad(
                    gpui::Bounds {
                        origin: point(px(dox + dev.x * scale + e * 0.5), px(doy + dev.y * scale + e * 0.5)),
                        size: size(px((dev.w * scale - e).max(1.0)), px((dev.h * scale - e).max(1.0))),
                    },
                    px(r),
                    rgba(0x00000000),
                    px(e),
                    edge_col,
                    border_color_kind(),
                ));
            }
            Kind::Keyboard => {
                let ext = board_extent(dev, 0.35);
                let art = keyboard_art(&dev.id);
                let (cx, cy, cw_u, ch_u) = if let Some(a) = art {
                    (ext.ox + a.case[0], ext.oy + a.case[1], a.case[2] - a.case[0], a.case[3] - a.case[1])
                } else {
                    (dev.x, dev.y, dev.w, dev.h)
                };
                // Wrist rest if present
                if let Some(a) = art
                    && let Some([rl, rt, rr, rb]) = a.rest
                {
                    let rr_rect = gpui::Bounds {
                        origin: point(px(dox + (ext.ox + rl) * scale), px(doy + (ext.oy + rt + 0.08) * scale)),
                        size: size(px((rr - rl) * scale), px((rb - rt - 0.08) * scale)),
                    };
                    window.paint_quad(quad(
                        rr_rect,
                        px(0.25 * scale),
                        finish.shell_top.opacity(alpha),
                        px(1.0),
                        finish.case_edge,
                        border_color_kind(),
                    ));
                }
                // Side dial / buttons (BlackWidow V4 Pro 75%)
                if let Some(a) = art {
                    if let Some([dt, db]) = a.side_dial {
                        let d_rect = gpui::Bounds {
                            origin: point(
                                px(dox + (ext.ox + a.case[2] - 0.3) * scale),
                                px(doy + (ext.oy + dt) * scale),
                            ),
                            size: size(px(0.48 * scale), px((db - dt) * scale)),
                        };
                        window.paint_quad(quad(
                            d_rect,
                            px(0.1 * scale),
                            finish.cap_skirt.opacity(alpha),
                            px(1.0),
                            finish.case_edge,
                            border_color_kind(),
                        ));
                    }
                    for [bt, bb] in &a.side_buttons {
                        let b_rect = gpui::Bounds {
                            origin: point(
                                px(dox + (ext.ox + a.case[2] - 0.05) * scale),
                                px(doy + (ext.oy + bt) * scale),
                            ),
                            size: size(px(0.12 * scale), px((bb - bt) * scale)),
                        };
                        window.paint_quad(fill(b_rect, finish.cap_skirt.opacity(alpha)));
                    }
                }
                // Case body
                let case_rect = gpui::Bounds {
                    origin: point(px(dox + cx * scale), px(doy + cy * scale)),
                    size: size(px(cw_u * scale), px(ch_u * scale)),
                };
                window.paint_quad(quad(
                    case_rect,
                    px(0.25 * scale),
                    finish.case.opacity(alpha),
                    px(1.0),
                    finish.case_edge,
                    border_color_kind(),
                ));
                // Front lip seam
                if let Some(a) = art
                    && let Some(lip) = a.lip
                {
                    let lip_y = doy + (ext.oy + lip) * scale;
                    window.paint_quad(fill(
                        gpui::Bounds {
                            origin: point(px(dox + cx * scale), px(lip_y)),
                            size: size(px(cw_u * scale), px(1.0)),
                        },
                        finish.seam_line.opacity(alpha),
                    ));
                }
                // Recessed frames
                let keys: Vec<_> = dev.shapes.iter().filter(|s| s.is_key && !is_strip_led(&s.name)).collect();
                let own_frames = art.map(|a| a.frames.as_slice()).unwrap_or(&[]);
                for group in key_frames(&keys, own_frames, 0.1, 0.2) {
                    for [fx, fy, fw, fh] in group {
                        window.paint_quad(fill(
                            gpui::Bounds {
                                origin: point(px(dox + fx * scale), px(doy + fy * scale)),
                                size: size(px(fw * scale), px(fh * scale)),
                            },
                            finish.plate.opacity(alpha),
                        ));
                    }
                }
                // OLED screen cutout
                if let Some(a) = art
                    && let Some([ox_o, oy_o, ow_o, oh_o]) = a.oled
                {
                    window.paint_quad(quad(
                        gpui::Bounds {
                            origin: point(px(dox + (ext.ox + ox_o) * scale), px(doy + (ext.oy + oy_o) * scale)),
                            size: size(px(ow_o * scale), px(oh_o * scale)),
                        },
                        px(0.1 * scale),
                        rgba(0x1A1816FF).opacity(alpha),
                        px(1.0),
                        finish.case_edge,
                        border_color_kind(),
                    ));
                }
                // Keys & underglow LEDs
                for (si, s) in dev.shapes.iter().enumerate() {
                    let col = color_of(si);
                    if s.is_key && !is_strip_led(&s.name) {
                        let kw = (s.w - 0.14).max(0.2) * scale;
                        let kh = (s.h - 0.14).max(0.2) * scale;
                        let kx = dox + s.x * scale - kw * 0.5;
                        let ky = doy + s.y * scale - kh * 0.5;
                        let cap_rect = gpui::Bounds { origin: point(px(kx), px(ky)), size: size(px(kw), px(kh)) };
                        let skirt = lit_cap_skirt(col);
                        window.paint_quad(fill(cap_rect, skirt).corner_radii(px((0.12 * scale).max(2.0))));
                        let inset = (0.07 * scale).max(1.0);
                        let face_rect = gpui::Bounds {
                            origin: point(px(kx + inset), px(ky + inset * 0.5)),
                            size: size(px((kw - inset * 2.0).max(1.0)), px((kh - inset * 1.8).max(1.0))),
                        };
                        window.paint_quad(fill(face_rect, col).corner_radii(px((0.09 * scale).max(1.5))));
                    } else {
                        let lw = (0.24 * scale).max(3.0);
                        let lh = (0.36 * scale).max(3.0);
                        let led_rect = gpui::Bounds {
                            origin: point(px(dox + s.x * scale - lw * 0.5), px(doy + s.y * scale - lh * 0.5)),
                            size: size(px(lw), px(lh)),
                        };
                        window.paint_quad(fill(led_rect, col).corner_radii(px(2.0)));
                    }
                }
            }
            Kind::Mouse => {
                if let Some(art) = mouse_art(&dev.id) {
                    let u = dev.h / art.body_box.h;
                    let cx = art.body_box.x + art.body_box.w * 0.5;
                    let cy = art.body_box.y + art.body_box.h * 0.5;
                    let fx = dev.x + dev.w * 0.5 - (cx - art.view.x) * u;
                    let fy = dev.y + dev.h * 0.5 - (cy - art.view.y) * u;
                    let art_scale = u * scale;
                    let art_ox = dox + (fx - art.view.x * u) * scale;
                    let art_oy = doy + (fy - art.view.y * u) * scale;
                    let shape_names: Vec<String> = dev.shapes.iter().map(|s| s.name.clone()).collect();
                    let roles = led_roles(&shape_names);
                    let color_by_name = |name: &str| -> gpui::Hsla {
                        dev.shapes
                            .iter()
                            .position(|s| s.name == name)
                            .map(color_of)
                            .unwrap_or_else(|| finish.led_off.opacity(alpha))
                    };
                    let map = |mx: f32, my: f32| map_point(mx, my, art_ox, art_oy, art_scale);

                    // Underglow strip segments
                    let parts = strip_parts(art, roles.strip.len());
                    let s_ratio = art.body_box.h / 496.0;
                    for (k, pts) in parts.iter().enumerate() {
                        if let Some(path) = build_polyline_stroke(pts, px((9.0 * s_ratio * art_scale).max(2.0)), map) {
                            let col = roles.strip.get(k).map(|n| color_by_name(n)).unwrap_or(finish.led_off);
                            window.paint_path(path, col);
                        }
                    }
                    // Silhouette fill + border
                    if let Some(body_path) = build_fill_path(&art.body_cmds, map) {
                        window.paint_path(body_path, finish.case.opacity(alpha));
                    }
                    if let Some(outline) = build_stroke_path(&art.body_cmds, px(1.3), map) {
                        window.paint_path(outline, finish.seam_line.opacity(alpha));
                    }
                    // Panel seams
                    for seam in &art.seam_cmds {
                        if let Some(p) = build_stroke_path(seam, px(1.0), map) {
                            window.paint_path(p, finish.seam_line.opacity(alpha));
                        }
                    }
                    // Wheel well + wheel
                    if let Some(well) = build_fill_path(&art.well_cmds, map) {
                        window.paint_path(well, finish.case.opacity(alpha));
                    }
                    if let Some(wc) = art.region_cmds.get("WHEEL_CLICK")
                        && let Some(wp) = build_fill_path(wc, map)
                    {
                        let wheel_col = roles.wheel.map(color_by_name).unwrap_or(finish.shell_top.opacity(alpha));
                        window.paint_path(wp, wheel_col);
                    }
                    if let Some(tread) = build_stroke_path(&art.tread_cmds, px(1.0), map) {
                        window.paint_path(tread, finish.seam_line.opacity(alpha));
                    }
                    // Side buttons
                    for key in ["FORWARD", "BACK", "CLUTCH", "SCROLL_MODE", "DPI_BUTTON"] {
                        if let Some(rc) = art.region_cmds.get(key)
                            && let Some(p) = build_fill_path(rc, map)
                        {
                            window.paint_path(p, finish.shell_top.opacity(alpha));
                        }
                    }
                    // Spiral brand mark at logo LED position
                    let spiral_s = 1.7 * s_ratio * art_scale;
                    let sx_off = art_ox + (art.logo[0] - 12.0 * 1.7 * s_ratio) * art_scale;
                    let sy_off = art_oy + (art.logo[1] - 12.0 * 1.7 * s_ratio) * art_scale;
                    let logo_col = roles.logo.map(color_by_name).unwrap_or(finish.seam_line.opacity(alpha));
                    if let Some(sp) = build_stroke_path(spiral_cmds(), px(1.6), |lx, ly| {
                        point(px(sx_off + lx * spiral_s), px(sy_off + ly * spiral_s))
                    }) {
                        window.paint_path(sp, logo_col);
                    }
                } else {
                    paint_generic_device(dox, doy, scale, *kind, dev, &finish, alpha, color_of, window);
                }
            }
            _ => {
                paint_generic_device(dox, doy, scale, *kind, dev, &finish, alpha, color_of, window);
            }
        }

        // Chosen device two-tone outline
        if snap.chosen.contains(&dev.id) {
            let (fx, fy, fw, fh) = device_frame_box(*kind, dev);
            let outer_r = gpui::Bounds {
                origin: point(px(dox + (fx - 0.15) * scale), px(doy + (fy - 0.15) * scale)),
                size: size(px((fw + 0.3) * scale), px((fh + 0.3) * scale)),
            };
            window.paint_quad(quad(
                outer_r,
                px(8.0),
                rgba(0x00000000),
                px(2.0),
                finish.desk_select_outer,
                border_color_kind(),
            ));
            let inner_r = gpui::Bounds {
                origin: point(px(dox + (fx - 0.15) * scale + 2.0), px(doy + (fy - 0.15) * scale + 2.0)),
                size: size(px(((fw + 0.3) * scale - 4.0).max(1.0)), px(((fh + 0.3) * scale - 4.0).max(1.0))),
            };
            window.paint_quad(quad(
                inner_r,
                px(6.0),
                rgba(0x00000000),
                px(1.0),
                finish.desk_select_inner,
                border_color_kind(),
            ));
        }

        // Marked Studio lights outline
        if !snap.marked.is_empty() && !layout::is_external(&dev.id) {
            for s in &dev.shapes {
                let key = format!("{}/{}", dev.id, s.name);
                if !snap.marked.contains(&key) {
                    continue;
                }
                let m_rect = if *kind == Kind::Mousemat {
                    gpui::Bounds {
                        origin: point(px(dox + dev.x * scale), px(doy + dev.y * scale)),
                        size: size(px(dev.w * scale), px(dev.h * scale)),
                    }
                } else {
                    let mw = (if s.is_key { s.w } else { 0.5 }) * scale;
                    let mh = (if s.is_key { s.h } else { 0.5 }) * scale;
                    gpui::Bounds {
                        origin: point(px(dox + s.x * scale - mw * 0.5), px(doy + s.y * scale - mh * 0.5)),
                        size: size(px(mw), px(mh)),
                    }
                };
                window.paint_quad(quad(
                    m_rect,
                    px(3.0),
                    rgba(0x00000000),
                    px(2.0),
                    finish.desk_select_outer,
                    border_color_kind(),
                ));
            }
        }
    }

    // Wheel center crosshair
    if let Some([wx, wy]) = snap.wheel_center {
        let sx = ox + wx * scale;
        let sy = oy + wy * scale;
        let r = 10.0f32;
        window.paint_quad(quad(
            gpui::Bounds { origin: point(px(sx - r), px(sy - r)), size: size(px(r * 2.0), px(r * 2.0)) },
            px(r),
            rgba(0x161514CC),
            px(2.0),
            finish.desk_select_outer,
            border_color_kind(),
        ));
        window.paint_quad(fill(
            gpui::Bounds { origin: point(px(sx - 6.0), px(sy - 1.0)), size: size(px(12.0), px(2.0)) },
            finish.desk_select_outer,
        ));
        window.paint_quad(fill(
            gpui::Bounds { origin: point(px(sx - 1.0), px(sy - 6.0)), size: size(px(2.0), px(12.0)) },
            finish.desk_select_outer,
        ));
    }

    // Marquee selection box (two-tone border stays legible on both light and dark grounds)
    if let Some((mx0, my0, mx1, my1)) = snap.drag_marquee {
        let rx0 = ox + mx0.min(mx1) * scale;
        let ry0 = oy + my0.min(my1) * scale;
        let rw = ((mx1 - mx0).abs() * scale).max(2.0);
        let rh = ((my1 - my0).abs() * scale).max(2.0);
        window.paint_quad(quad(
            gpui::Bounds { origin: point(px(rx0), px(ry0)), size: size(px(rw), px(rh)) },
            px(2.0),
            rgba(0x88847D22),
            px(1.5),
            finish.desk_select_outer,
            border_color_kind(),
        ));
        if rw > 4.0 && rh > 4.0 {
            window.paint_quad(quad(
                gpui::Bounds { origin: point(px(rx0 + 1.5), px(ry0 + 1.5)), size: size(px(rw - 3.0), px(rh - 3.0)) },
                px(1.5),
                rgba(0x00000000),
                px(1.0),
                finish.desk_select_inner,
                border_color_kind(),
            ));
        }
    }
}

fn border_color_kind() -> gpui::BorderStyle {
    gpui::BorderStyle::Solid
}

#[allow(clippy::too_many_arguments)]
fn paint_generic_device(
    dox: f32,
    doy: f32,
    scale: f32,
    kind: Kind,
    dev: &PlacedDevice,
    finish: &DeviceFinish,
    alpha: f32,
    color_of: impl Fn(usize) -> gpui::Hsla,
    window: &mut gpui::Window,
) {
    use gpui::{fill, point, px, quad, size};
    let rw = (dev.w * scale).max(6.0);
    let rh = (dev.h * scale).max(6.0);
    let rect =
        gpui::Bounds { origin: point(px(dox + dev.x * scale), px(doy + dev.y * scale)), size: size(px(rw), px(rh)) };
    let radius = if kind == Kind::Mouse { px((rw * 0.44).min(rh * 0.28).max(8.0)) } else { px(6.0) };
    window.paint_quad(quad(rect, radius, finish.case.opacity(alpha), px(1.0), finish.case_edge, border_color_kind()));
    let dot = (0.36 * scale).max(5.0);
    for (si, s) in dev.shapes.iter().enumerate() {
        window.paint_quad(
            fill(
                gpui::Bounds {
                    origin: point(px(dox + s.x * scale - dot * 0.5), px(doy + s.y * scale - dot * 0.5)),
                    size: size(px(dot), px(dot)),
                },
                color_of(si),
            )
            .corner_radii(px(dot * 0.5)),
        );
    }
}

/// Return all non-external device shapes whose centers fall inside desk rectangle `(x0, y0)..(x1, y1)`.
pub fn shapes_in_rect(desk: &Desk, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<LightPair> {
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    let mut out = Vec::new();
    for (_kind, d) in &desk.devices {
        if layout::is_external(&d.id) {
            continue;
        }
        for s in &d.shapes {
            if s.x >= min_x && s.x <= max_x && s.y >= min_y && s.y <= max_y {
                out.push((d.id.clone(), s.name.clone()));
            }
        }
    }
    out
}

/// Apply an Arrange move delta onto `config.desk`.
pub fn apply_arrange_move(config: &mut Config, desk: &Desk, id: &str, dx: f32, dy: f32, fine: bool) {
    let base = desk.placement_of(id).unwrap_or(Placement { x: 0.0, y: 0.0 });
    config.desk.insert(id.to_string(), Placement { x: snap_desk(base.x + dx, fine), y: snap_desk(base.y + dy, fine) });
}

pub fn apply_marquee_lights(
    current_mask: &uncoil_core::effect::Mask,
    found: &[LightPair],
    mode: MarqueeMode,
) -> uncoil_core::effect::Mask {
    match mode {
        MarqueeMode::Replace => uncoil_core::effect::Mask::Lights { lights: found.to_vec() },
        MarqueeMode::Add => crate::art::catalog::paint_many(current_mask, found, true),
        MarqueeMode::Subtract => crate::art::catalog::paint_many(current_mask, found, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desk_cache_reuses_desk_until_topology_changes() {
        let mut cache = DeskCache::new();
        let conn = vec!["razer-blackwidow-v4-pro-75".to_string(), "razer-basilisk-v3-pro".to_string()];
        let placements = HashMap::new();
        let d1 = cache.get(&conn, &[], &placements);
        let d2 = cache.get(&conn, &[], &placements);
        assert!(std::rc::Rc::ptr_eq(&d1, &d2));
        let mut moved = placements.clone();
        moved.insert("razer-basilisk-v3-pro".into(), Placement { x: 25.0, y: 4.0 });
        let d3 = cache.get(&conn, &[], &moved);
        assert_eq!(d3.placement_of("razer-basilisk-v3-pro"), Some(Placement { x: 25.0, y: 4.0 }));
    }

    #[test]
    fn viewport_zoom_pan_and_reduced_motion_behave() {
        let mut vp = DeskViewport::default();
        vp.zoom_at(100.0, 100.0, 2.0);
        assert!((vp.zoom - 2.0).abs() < 1e-5);
        vp.zoom_at(100.0, 100.0, 99.0);
        assert!((vp.zoom - MAX_ZOOM).abs() < 1e-5);
        vp.fit();
        assert_eq!((vp.zoom, vp.pan_x, vp.pan_y), (1.0, 0.0, 0.0));
        let before = vp.sim_t;
        assert!(!vp.advance(0.016, true));
        assert_eq!(vp.sim_t, before);
        assert!(vp.advance(0.016, false));
        assert!(vp.sim_t > before);
    }

    #[test]
    fn marquee_modes_replace_add_and_subtract() {
        use uncoil_core::effect::Mask;
        let base = Mask::Lights { lights: vec![("kb".into(), "A".into())] };
        let sel = vec![("kb".into(), "W".into()), ("kb".into(), "S".into())];
        assert_eq!(apply_marquee_lights(&base, &sel, MarqueeMode::Replace), Mask::Lights { lights: sel.clone() });
        let added = apply_marquee_lights(&base, &sel, MarqueeMode::Add);
        assert_eq!(crate::art::catalog::lights_of_mask(&added).len(), 3);
        let sub = apply_marquee_lights(&added, &[("kb".into(), "W".into())], MarqueeMode::Subtract);
        assert_eq!(crate::art::catalog::lights_of_mask(&sub).len(), 2);
    }

    #[test]
    fn audio_at_stays_in_unit_range_and_oscillates() {
        let vals: Vec<f32> = (0..100).map(|i| audio_at(i as f32 * 0.1)).collect();
        assert!(vals.iter().all(|&v| (0.0..=1.0).contains(&v)));
        let min = vals.iter().copied().fold(f32::INFINITY, f32::min);
        let max = vals.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(max - min > 0.3, "expected live audio oscillation, got {min}..{max}");
    }
}
