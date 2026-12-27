//! Desk → Studio view: layered effect editor with 60 fps `DeskPreview`, brush/marquee light picking,
//! quick-select presets, solo preview, reorder/duplicate/delete/opacity/mask controls, and undo/redo.

use gpui::{FontWeight, ParentElement, Role, Styled, Window, div, prelude::*, px};
use std::collections::HashSet;
use std::rc::Rc;
use uncoil_core::config::Config;
use uncoil_core::effect::{Effect, Mask, StudioLayer};
use uncoil_core::layout::Desk;

use crate::art::catalog::{
    EFFECT_CATALOG, KeyGroupPreset, MAX_STUDIO_LAYERS, coverage_label, ensure_studio, invert_lights, lights_for_preset,
    lights_of_mask, marked_set, paint_mask, switch_effect_kind,
};
use crate::battery::short_name;
use crate::canvas::desk_preview::{DeskViewport, SelectionTool, apply_arrange_move, apply_marquee_lights};
use crate::canvas::effect_swatch::mini_effect_swatch;
use crate::components::effect_settings::effect_settings_panel;
use crate::components::primitives::{
    PersistenceScope, field_label, hint_text, page_title, primary_button, quiet_button, scope_badge, section_card,
    section_title, segmented_control, slider_row, toggle_switch,
};
use crate::theme::{RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};
use crate::tray::{default_effect, kind_of};
use crate::views::lighting::{LightingAction, LightingHandler, render_desk_preview_box};

pub struct StudioViewState {
    pub selected: usize,
    pub solo: bool,
    pub tool: SelectionTool,
    pub adding: bool,
    pub selected_color_slot: usize,
}

impl Default for StudioViewState {
    fn default() -> Self {
        Self { selected: 0, solo: false, tool: SelectionTool::Brush, adding: false, selected_color_slot: 0 }
    }
}

pub enum StudioAction {
    SelectLayer(usize),
    ToggleAddPicker,
    AddLayer,
    AddLayerKind(&'static str, bool),
    SelectColorSlot(usize),
    DuplicateLayer(usize),
    MoveUp(usize),
    MoveDown(usize),
    DeleteLayer(usize),
    ToggleEnabled(usize),
    ToggleSolo,
    SetOpacity(f32),
    SetMaskKind(&'static str),
    ToggleDeviceInMask(String),
    ApplyPreset(KeyGroupPreset),
    InvertLights,
    ClearLights,
    SetEffectKind(&'static str),
    UpdateLayerEffect(Effect),
    SetTool(SelectionTool),
    Preview(LightingAction),
    Undo,
    Redo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MaskKind {
    All,
    Devices,
    Lights,
}

pub fn apply_studio_action(
    state: &mut StudioViewState,
    config: &mut Config,
    desk: &Desk,
    viewport: &mut DeskViewport,
    action: StudioAction,
    mut record: impl FnMut(Option<&'static str>),
) -> bool {
    match action {
        StudioAction::SelectLayer(idx) => {
            state.selected = idx;
            state.selected_color_slot = 0;
            false
        }
        StudioAction::ToggleAddPicker => {
            state.adding = !state.adding;
            false
        }
        StudioAction::SelectColorSlot(slot) => {
            state.selected_color_slot = slot;
            false
        }
        StudioAction::SetTool(tool) => {
            state.tool = tool;
            viewport.tool = tool;
            false
        }
        StudioAction::ToggleSolo => {
            state.solo = !state.solo;
            false
        }
        StudioAction::AddLayer => {
            record(None);
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && layers.len() < MAX_STUDIO_LAYERS
            {
                let n = layers.len() + 1;
                layers.push(StudioLayer {
                    name: format!("Layer {n}"),
                    enabled: true,
                    opacity: 1.0,
                    effect: default_effect("static").unwrap_or(Effect::Off),
                    mask: Mask::Lights { lights: Vec::new() },
                });
                state.selected = layers.len() - 1;
                state.selected_color_slot = 0;
            }
            true
        }
        StudioAction::AddLayerKind(kind, painted) => {
            record(None);
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && layers.len() < MAX_STUDIO_LAYERS
            {
                let label = EFFECT_CATALOG.iter().find(|m| m.kind == kind).map(|m| m.label).unwrap_or("Layer");
                layers.push(StudioLayer {
                    name: if painted { "Painted lights".into() } else { label.into() },
                    enabled: true,
                    opacity: 1.0,
                    effect: default_effect(kind).unwrap_or(Effect::Off),
                    mask: if painted { Mask::Lights { lights: Vec::new() } } else { Mask::All },
                });
                state.selected = layers.len() - 1;
                state.adding = false;
                state.selected_color_slot = 0;
            } else {
                state.adding = false;
            }
            true
        }
        StudioAction::DuplicateLayer(idx) => {
            record(None);
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && idx < layers.len()
                && layers.len() < MAX_STUDIO_LAYERS
            {
                let mut copy = layers[idx].clone();
                copy.name = format!("{} copy", copy.name);
                let insert_at = idx + 1;
                layers.insert(insert_at, copy);
                state.selected = insert_at;
                state.selected_color_slot = 0;
            }
            true
        }
        StudioAction::MoveUp(idx) => {
            // UI displays top-most (highest index) first; moving "up" swaps toward the end.
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && idx + 1 < layers.len()
            {
                record(None);
                layers.swap(idx, idx + 1);
                state.selected = idx + 1;
                return true;
            }
            false
        }
        StudioAction::MoveDown(idx) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && idx > 0
                && idx < layers.len()
            {
                record(None);
                layers.swap(idx, idx - 1);
                state.selected = idx - 1;
                return true;
            }
            false
        }
        StudioAction::DeleteLayer(idx) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && layers.len() > 1
                && idx < layers.len()
            {
                record(None);
                layers.remove(idx);
                state.selected = state.selected.min(layers.len().saturating_sub(1));
                state.selected_color_slot = 0;
                return true;
            }
            false
        }
        StudioAction::ToggleEnabled(idx) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(idx)
            {
                record(None);
                l.enabled = !l.enabled;
                return true;
            }
            false
        }
        StudioAction::SetOpacity(v) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(Some("studio-opacity"));
                l.opacity = v.clamp(0.0, 1.0);
                return true;
            }
            false
        }
        StudioAction::SetMaskKind(kind) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                l.mask = match kind {
                    "devices" => Mask::Devices { ids: Vec::new() },
                    "lights" => Mask::Lights { lights: lights_of_mask(&l.mask) },
                    _ => Mask::All,
                };
                return true;
            }
            false
        }
        StudioAction::ToggleDeviceInMask(dev_id) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                if let Mask::Devices { ids } = &mut l.mask {
                    if let Some(pos) = ids.iter().position(|x| x == &dev_id) {
                        ids.remove(pos);
                    } else {
                        ids.push(dev_id);
                    }
                } else {
                    l.mask = Mask::Devices { ids: vec![dev_id] };
                }
                return true;
            }
            false
        }
        StudioAction::ApplyPreset(preset) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                l.mask = Mask::Lights { lights: lights_for_preset(&desk.devices, preset) };
                return true;
            }
            false
        }
        StudioAction::InvertLights => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                let placed: Vec<_> = desk.devices.iter().map(|(_, d)| d.clone()).collect();
                l.mask = invert_lights(&l.mask, &placed);
                return true;
            }
            false
        }
        StudioAction::ClearLights => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                l.mask = Mask::Lights { lights: Vec::new() };
                return true;
            }
            false
        }
        StudioAction::SetEffectKind(kind) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(None);
                state.selected_color_slot = 0;
                switch_effect_kind(&mut l.effect, kind);
                return true;
            }
            false
        }
        StudioAction::UpdateLayerEffect(next) => {
            ensure_studio(config);
            if let Effect::Studio { layers } = &mut config.effect
                && let Some(l) = layers.get_mut(state.selected)
            {
                record(Some("studio-fx"));
                l.effect = next;
                return true;
            }
            false
        }
        StudioAction::Preview(la) => match la {
            LightingAction::PickLight(dev_id, shape, add) => {
                ensure_studio(config);
                if let Effect::Studio { layers } = &mut config.effect
                    && let Some(l) = layers.get_mut(state.selected)
                {
                    record(Some("studio-pick"));
                    l.mask = paint_mask(&l.mask, (dev_id, shape), add);
                    return true;
                }
                false
            }
            LightingAction::MarqueeLights(found, mode) => {
                ensure_studio(config);
                if let Effect::Studio { layers } = &mut config.effect
                    && let Some(l) = layers.get_mut(state.selected)
                {
                    record(None);
                    l.mask = apply_marquee_lights(&l.mask, &found, mode);
                    return true;
                }
                false
            }
            LightingAction::SetWheelCenter(center) => {
                ensure_studio(config);
                if let Effect::Studio { layers } = &mut config.effect
                    && let Some(l) = layers.get_mut(state.selected)
                    && let Effect::Wheel { period_s, reverse, .. } = l.effect
                {
                    record(Some("studio-wheel"));
                    l.effect = Effect::Wheel { period_s, reverse, center };
                    return true;
                }
                false
            }
            LightingAction::TogglePause => {
                viewport.paused = !viewport.paused;
                false
            }
            LightingAction::ToggleArrange => {
                viewport.arranging = !viewport.arranging;
                false
            }
            LightingAction::ArrangeMove(id, dx, dy, fine) => {
                record(None);
                apply_arrange_move(config, desk, &id, dx, dy, fine);
                true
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
            LightingAction::SimulateKeyPress(x, y) => {
                viewport.presses.push(uncoil_core::effect::Press { x, y, t: viewport.sim_t });
                false
            }
            _ => false,
        },
        StudioAction::Undo | StudioAction::Redo => false,
    }
}

pub type StudioHandler = Rc<dyn Fn(StudioAction, &mut Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
pub fn render_studio_view(
    state: &StudioViewState,
    config: &Config,
    desk: Rc<Desk>,
    viewport: &DeskViewport,
    vp_ref: Rc<std::cell::RefCell<DeskViewport>>,
    connected: &HashSet<String>,
    reduced_motion: bool,
    can_undo: bool,
    can_redo: bool,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: StudioHandler,
) -> gpui::Div {
    let fallback_layer = StudioLayer {
        name: "Whole desk".into(),
        enabled: true,
        opacity: 1.0,
        effect: config.effect.clone(),
        mask: Mask::All,
    };
    let layers: &[StudioLayer] = match &config.effect {
        Effect::Studio { layers } if !layers.is_empty() => layers.as_slice(),
        _ => std::slice::from_ref(&fallback_layer),
    };
    let selected_idx = state.selected.min(layers.len().saturating_sub(1));
    let selected = &layers[selected_idx];

    let solo_override = if state.solo {
        let mut solo_layer = selected.clone();
        solo_layer.enabled = true;
        Some(Effect::Studio { layers: vec![solo_layer] })
    } else {
        None
    };

    let marked = marked_set(&selected.mask);
    let wheel_center = match &selected.effect {
        Effect::Wheel { center, .. } => Some(DeskViewport::effective_wheel_center(&desk, *center)),
        _ => None,
    };
    let pick_mode = matches!(selected.mask, Mask::Lights { .. } | Mask::Keys { .. });

    let a_undo = on_action.clone();
    let a_redo = on_action.clone();
    let a_paint = on_action.clone();
    let a_add = on_action.clone();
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
                .child(page_title("Studio", theme))
                .child(scope_badge(PersistenceScope::Computer, theme)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    quiet_button("studio-undo", "Undo", !can_undo, theme)
                        .h(px(30.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_undo(StudioAction::Undo, w, cx)),
                )
                .child(
                    quiet_button("studio-redo", "Redo", !can_redo, theme)
                        .h(px(30.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_redo(StudioAction::Redo, w, cx)),
                )
                .child(
                    quiet_button("studio-paint-lights", "Paint lights", layers.len() >= MAX_STUDIO_LAYERS, theme)
                        .h(px(30.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_paint(StudioAction::AddLayerKind("static", true), w, cx)),
                )
                .child(
                    primary_button("studio-add", "Add layer", layers.len() >= MAX_STUDIO_LAYERS, theme)
                        .h(px(30.0))
                        .px(px(12.0))
                        .on_click(move |_, w, cx| a_add(StudioAction::ToggleAddPicker, w, cx)),
                ),
        );

    let a_prev = on_action.clone();
    let preview_cb: LightingHandler = Rc::new(move |la, w, cx| a_prev(StudioAction::Preview(la), w, cx));

    let a_tool = on_action.clone();
    let a_inv = on_action.clone();
    let a_clr = on_action.clone();

    let mut presets_row = div().flex().flex_wrap().items_center().gap(px(6.0));
    if pick_mode {
        presets_row = presets_row.child(segmented_control(
            "studio-tool",
            "Selection tool",
            &[(SelectionTool::Brush, "Brush"), (SelectionTool::Marquee, "Marquee")],
            state.tool,
            theme,
            move |t, w, cx| a_tool(StudioAction::SetTool(t), w, cx),
        ));
        for (idx, preset) in KeyGroupPreset::ALL.iter().copied().enumerate() {
            let ap = on_action.clone();
            presets_row = presets_row.child(
                quiet_button(("preset", idx), preset.label(), false, theme)
                    .h(px(28.0))
                    .px(px(10.0))
                    .on_click(move |_, w, cx| ap(StudioAction::ApplyPreset(preset), w, cx)),
            );
        }
        presets_row = presets_row
            .child(
                quiet_button("preset-invert", "Invert", false, theme)
                    .h(px(28.0))
                    .px(px(10.0))
                    .on_click(move |_, w, cx| a_inv(StudioAction::InvertLights, w, cx)),
            )
            .child(
                quiet_button("preset-clear", "Clear", false, theme)
                    .h(px(28.0))
                    .px(px(10.0))
                    .on_click(move |_, w, cx| a_clr(StudioAction::ClearLights, w, cx)),
            );
    }

    // Layer stack (top-most first)
    let mut stack =
        div().id("studio-layer-stack").role(Role::List).aria_label("Studio layers").flex().flex_col().gap(px(6.0));

    let dev_name = |id: &str| {
        desk.devices
            .iter()
            .find(|(_, d)| d.id == id)
            .map(|(_, d)| short_name(&d.name).to_string())
            .unwrap_or_else(|| id.to_string())
    };
    for rev_i in (0..layers.len()).rev() {
        let l = &layers[rev_i];
        let is_sel = rev_i == selected_idx;
        let a_sel = on_action.clone();
        let a_en = on_action.clone();
        let a_dup = on_action.clone();
        let a_up = on_action.clone();
        let a_dn = on_action.clone();
        let a_del = on_action.clone();
        let covers = coverage_label(&l.mask, dev_name);
        let fx_name = kind_of(&l.effect).unwrap_or_else(|| "effect".into());

        stack = stack.child(
            div()
                .id(("layer-row", rev_i))
                .role(Role::Button)
                .aria_label(format!("{}, {}, {}", l.name, fx_name, covers))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(if is_sel { theme.select } else { theme.seam })
                .when(is_sel, |s| s.border_2().border_color(theme.select))
                .bg(theme.surface)
                .on_click(move |_, w, cx| a_sel(StudioAction::SelectLayer(rev_i), w, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .when(!l.enabled, |s| s.opacity(0.45))
                        .child(mini_effect_swatch(l.effect.clone(), 34.0, 24.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.ink)
                                        .child(l.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(theme.ink_3)
                                        .child(format!("{fx_name} · {covers} · {:.0}%", (l.opacity * 100.0).round())),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            quiet_button(("layer-en", rev_i), if l.enabled { "Hide" } else { "Show" }, false, theme)
                                .h(px(26.0))
                                .px(px(8.0))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    a_en(StudioAction::ToggleEnabled(rev_i), w, cx);
                                }),
                        )
                        .child(
                            quiet_button(("layer-up", rev_i), "↑", rev_i + 1 >= layers.len(), theme)
                                .aria_label("Move layer up")
                                .h(px(26.0))
                                .w(px(26.0))
                                .px(px(0.0))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    a_up(StudioAction::MoveUp(rev_i), w, cx);
                                }),
                        )
                        .child(
                            quiet_button(("layer-dn", rev_i), "↓", rev_i == 0, theme)
                                .aria_label("Move layer down")
                                .h(px(26.0))
                                .w(px(26.0))
                                .px(px(0.0))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    a_dn(StudioAction::MoveDown(rev_i), w, cx);
                                }),
                        )
                        .child(
                            quiet_button(("layer-dup", rev_i), "Duplicate", layers.len() >= MAX_STUDIO_LAYERS, theme)
                                .h(px(26.0))
                                .px(px(8.0))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    a_dup(StudioAction::DuplicateLayer(rev_i), w, cx);
                                }),
                        )
                        .child(
                            quiet_button(("layer-del", rev_i), "Delete", layers.len() <= 1, theme)
                                .h(px(26.0))
                                .px(px(8.0))
                                .on_click(move |_, w, cx| {
                                    cx.stop_propagation();
                                    a_del(StudioAction::DeleteLayer(rev_i), w, cx);
                                }),
                        ),
                ),
        );
    }

    let add_grid = if state.adding {
        let mut grid = div()
            .id("studio-add-grid")
            .role(Role::Group)
            .aria_label("Choose an effect to add as a layer")
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(theme.seam)
            .bg(theme.surface);
        for (idx, meta) in EFFECT_CATALOG.iter().enumerate() {
            let aa = on_action.clone();
            let kind = meta.kind;
            let surf2 = theme.surface_2;
            let seam = theme.seam;
            let select = theme.select;
            let chip_fx = default_effect(kind).unwrap_or(Effect::Off);
            grid = grid.child(
                div()
                    .id(("studio-add-card", idx))
                    .role(Role::Button)
                    .aria_label(format!("Add {} layer", meta.label))
                    .focusable()
                    .tab_stop(true)
                    .h(px(36.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(seam)
                    .bg(theme.raised)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.ink)
                    .hover(move |h| h.bg(surf2))
                    .focus_visible(move |f| f.border_2().border_color(select))
                    .on_click(move |_, w, cx| aa(StudioAction::AddLayerKind(kind, false), w, cx))
                    .child(mini_effect_swatch(chip_fx, 34.0, 24.0))
                    .child(meta.label),
            );
        }
        Some(grid)
    } else {
        None
    };

    let stage = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(render_desk_preview_box(
            "studio-desk",
            desk.clone(),
            config,
            solo_override.as_ref(),
            viewport,
            connected,
            &HashSet::new(),
            &marked,
            wheel_center,
            reduced_motion,
            pick_mode,
            theme,
            preview_cb,
            vp_ref,
        ))
        .when(pick_mode, |s| s.child(presets_row))
        .when(state.solo, |s| {
            s.child(hint_text(
                "Solo preview is on — only the selected layer is shown above without modifying other layers.",
                theme,
            ))
        })
        .when_some(add_grid, |s, g| s.child(g))
        .child(stack);

    // Right inspector for selected layer
    let cur_mask_kind = match selected.mask {
        Mask::All => MaskKind::All,
        Mask::Devices { .. } => MaskKind::Devices,
        Mask::Lights { .. } | Mask::Keys { .. } => MaskKind::Lights,
    };
    let a_solo = on_action.clone();
    let a_op = on_action.clone();
    let a_mk = on_action.clone();
    let a_fx = on_action.clone();
    let a_slot = on_action.clone();
    let cur_fx_kind = kind_of(&selected.effect).unwrap_or_default();

    let mut fx_chips = div().w_full().min_w(px(0.0)).flex().flex_wrap().gap(px(4.0));
    for (idx, meta) in EFFECT_CATALOG.iter().enumerate() {
        let on = cur_fx_kind == meta.kind;
        let af = on_action.clone();
        let kind = meta.kind;
        let chip_fx = if on { selected.effect.clone() } else { default_effect(kind).unwrap_or(Effect::Off) };
        let surf2 = theme.surface_2;
        let surf3 = theme.surface_3;
        let seam2 = theme.seam_2;
        let select = theme.select;
        let ink = theme.ink;
        let ink3 = theme.ink_3;
        let ink4 = theme.ink_4;
        fx_chips = fx_chips.child(
            div()
                .id(("studio-fx-kind", idx))
                .role(Role::Button)
                .aria_label(meta.label)
                .focusable()
                .tab_stop(true)
                .h(px(26.0))
                .px(px(7.0))
                .max_w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(5.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(if on { select } else { seam2 })
                .bg(if on { surf2 } else { SwatchTheme::transparent() })
                .text_color(ink)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .hover(move |h| h.bg(surf2).border_color(ink4))
                .active(move |a| a.bg(surf3).border_color(ink3))
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_click(move |_, w, cx| af(StudioAction::SetEffectKind(kind), w, cx))
                .child(mini_effect_swatch(chip_fx, 16.0, 12.0))
                .child(div().min_w(px(0.0)).truncate().child(meta.label)),
        );
    }

    let mut device_checks = div().w_full().min_w(px(0.0)).flex().flex_wrap().gap(px(4.0));
    if cur_mask_kind == MaskKind::Devices {
        for (idx, (_, dev)) in desk.devices.iter().enumerate() {
            let active = matches!(&selected.mask, Mask::Devices { ids } if ids.iter().any(|x| x == &dev.id));
            let ad = on_action.clone();
            let id_clone = dev.id.clone();
            device_checks = device_checks.child(
                quiet_button(("mask-dev", idx), short_name(&dev.name).to_string(), false, theme)
                    .h(px(26.0))
                    .px(px(8.0))
                    .max_w_full()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| ad(StudioAction::ToggleDeviceInMask(id_clone.clone()), w, cx)),
            );
        }
    }

    let panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(310.0)))
        .flex_shrink_0()
        .overflow_hidden()
        .child(section_title(selected.name.clone(), theme))
        .child(toggle_switch(
            "studio-solo",
            "Solo preview",
            Some("Preview only this layer without disabling others.".into()),
            state.solo,
            false,
            theme,
            move |_, w, cx| a_solo(StudioAction::ToggleSolo, w, cx),
        ))
        .child(slider_row(
            "studio-opacity",
            "Opacity",
            format!("{:.0}%", (selected.opacity * 100.0).round()),
            0.0,
            1.0,
            0.05,
            selected.opacity,
            Some(("0%", "100%")),
            false,
            theme,
            move |v, w, cx| a_op(StudioAction::SetOpacity(v), w, cx),
        ))
        .child(field_label("Covers", theme))
        .child(segmented_control(
            "studio-mask-kind",
            "Layer mask",
            &[(MaskKind::All, "Desk"), (MaskKind::Devices, "Devices"), (MaskKind::Lights, "Lights")],
            cur_mask_kind,
            theme,
            move |mk, w, cx| {
                let s = match mk {
                    MaskKind::All => "all",
                    MaskKind::Devices => "devices",
                    MaskKind::Lights => "lights",
                };
                a_mk(StudioAction::SetMaskKind(s), w, cx);
            },
        ))
        .when(cur_mask_kind == MaskKind::Devices, |s| s.child(device_checks))
        .child(field_label("Effect", theme))
        .child(fx_chips)
        .child(effect_settings_panel(
            &selected.effect,
            state.selected_color_slot,
            theme,
            move |next, w, cx| {
                a_fx(StudioAction::UpdateLayerEffect(next), w, cx);
            },
            move |slot, w, cx| {
                a_slot(StudioAction::SelectColorSlot(slot), w, cx);
            },
        ));

    let body = if viewport_w < STACK_BREAKPOINT {
        div().flex().flex_col().gap(px(16.0)).child(stage).child(panel)
    } else {
        div().flex().flex_row().items_start().gap(px(18.0)).child(stage).child(panel)
    };

    div().flex().flex_col().gap(px(16.0)).child(header).child(body)
}
