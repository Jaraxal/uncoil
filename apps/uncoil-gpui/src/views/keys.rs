//! Device → Keys / Buttons view (Hardware-Safety Reference Screen).
//! Stages onboard keymap edits into `WriteReviewDrawer`, enforces explicit profile selection
//! (never guessing profile 1 when multiple exist and active is unknown), gates experimental
//! devices behind `CheckNotice`, and sends `write: true` ONLY on explicit `Confirm save`.

use gpui::{
    FocusHandle, FontWeight, KeyDownEvent, KeyUpEvent, ParentElement, Role, Styled, Window, div, prelude::*, px,
};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use uncoil_core::device::Kind;
use uncoil_core::features::Feature;
use uncoil_core::features::keymap::{Function, Layer};
use uncoil_core::features::profile::ProfileInfo;
use uncoil_core::ipc::{Capabilities, KeyMapping, MacroInfo};
use uncoil_core::layout::PlacedDevice;

use crate::art::catalog::{
    action_name_with_macros, build_action_options, capture_gpui_keystroke, format_key_spec, format_macro_spec,
    friendly_key_name, gel_for_spec, modifiers_catalog, parse_key_mods_and_usage, parse_macro_spec,
    short_label_for_spec,
};
use crate::art::mice::mouse_art;
use crate::battery::short_name;
use crate::components::check_notice::{check_notice, feature_locked};
use crate::components::keyboard_diagram::{CapInfo, keyboard_diagram};
use crate::components::mouse_diagram::{MouseButtonRegion, mouse_diagram};
use crate::components::primitives::{
    PersistenceScope, apply_text_key, field_label, hint_text, outcome_line, page_title, quiet_button, scope_badge,
    section_card, section_title, segmented_control, text_input_box,
};
use crate::components::write_review_drawer::{
    StagedWriteItem, StagedWriteKind, StagedWriteOutcome, WriteReviewDrawerState, write_review_drawer,
};
use crate::theme::{GelKind, RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingKeyEdit {
    pub key_name: String,
    pub before_desc: String,
    pub after_spec: String,
    pub after_desc: String,
    pub kind: StagedWriteKind,
}

#[derive(Debug, Clone)]
pub struct KeysViewState {
    pub device_id: String,
    pub caps: Option<Capabilities>,
    pub profiles: Option<ProfileInfo>,
    pub selected_profile: Option<u8>,
    pub profile_needed: bool,
    pub layer: Layer,
    pub normal_map: HashMap<String, KeyMapping>,
    pub fn_map: HashMap<String, KeyMapping>,
    pub macros: Vec<MacroInfo>,
    pub selected_key: Option<String>,
    pub focused_key: Option<String>,
    pub search: String,
    pub draft_mods: Vec<String>,
    pub draft_usage: Option<String>,
    pub capturing: bool,
    pub capture_error: Option<String>,
    pub macro_mode: u8,
    pub macro_times: u8,
    pub staged: BTreeMap<String, PendingKeyEdit>,
    pub drawer: WriteReviewDrawerState,
    pub results: Option<Vec<StagedWriteOutcome>>,
    pub loading: bool,
    pub checking: bool,
    pub saving: bool,
    pub error: Option<String>,
}

impl KeysViewState {
    pub fn for_device(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            caps: None,
            profiles: None,
            selected_profile: None,
            profile_needed: false,
            layer: Layer::Normal,
            normal_map: HashMap::new(),
            fn_map: HashMap::new(),
            macros: Vec::new(),
            selected_key: None,
            focused_key: None,
            search: String::new(),
            draft_mods: Vec::new(),
            draft_usage: None,
            capturing: false,
            capture_error: None,
            macro_mode: 3,
            macro_times: 1,
            staged: BTreeMap::new(),
            drawer: WriteReviewDrawerState::default(),
            results: None,
            loading: false,
            checking: false,
            saving: false,
            error: None,
        }
    }

    pub fn disarm_capture(&mut self) {
        self.capturing = false;
        self.capture_error = None;
    }

    pub fn sync_draft_for_selected(&mut self) {
        let Some(sel) = self.selected_key.clone() else {
            self.draft_mods.clear();
            self.draft_usage = None;
            return;
        };
        let spec = self
            .staged
            .get(&sel)
            .map(|e| e.after_spec.clone())
            .or_else(|| self.active_map().get(&sel).map(|m| m.function.to_string()));
        if let Some(sp) = spec {
            if let Some((mods, usage)) = parse_key_mods_and_usage(&sp) {
                self.draft_mods = mods;
                self.draft_usage = usage;
            } else {
                self.draft_mods.clear();
                self.draft_usage = None;
            }
            if let Some((_, mode, times)) = parse_macro_spec(&sp) {
                self.macro_mode = mode;
                self.macro_times = times;
            }
        }
    }

    pub fn active_map(&self) -> &HashMap<String, KeyMapping> {
        match self.layer {
            Layer::Normal => &self.normal_map,
            Layer::Hypershift => &self.fn_map,
        }
    }

    pub fn staged_items(&self) -> Vec<StagedWriteItem> {
        let layer_tag = if self.layer == Layer::Hypershift { "Fn" } else { "Normal" };
        let prof = self.selected_profile.map(|p| format!("Profile {p} · ")).unwrap_or_default();
        self.staged
            .values()
            .map(|e| StagedWriteItem {
                id: e.key_name.clone(),
                label: format!("{prof}{} ({layer_tag})", friendly_key_name(&e.key_name)),
                before: e.before_desc.clone(),
                after: e.after_desc.clone(),
                kind: e.kind,
            })
            .collect()
    }

    /// Snapshot key binding device, connection, profile, layer, lock state, and staged edits.
    pub fn snapshot_key(&self, connected: bool) -> String {
        let locked = feature_locked(self.caps.as_ref(), Feature::Keymap);
        let items: Vec<String> =
            self.staged.values().map(|e| format!("{}={}:{:?}", e.key_name, e.after_spec, e.kind)).collect();
        format!(
            "{}|conn={connected}|prof={:?}|layer={}|lock={locked}|{}",
            self.device_id,
            self.selected_profile,
            self.layer.as_str(),
            items.join(",")
        )
    }

    pub fn sync_drawer(&mut self, connected: bool) {
        let locked = feature_locked(self.caps.as_ref(), Feature::Keymap);
        let disabled = !connected || locked || self.selected_profile.is_none();
        if disabled || self.saving {
            self.disarm_capture();
        }
        let snap = self.snapshot_key(connected);
        self.drawer.sync(disabled, self.saving, self.staged.is_empty(), &snap);
    }

    /// Choose initial profile safely: active if valid, sole profile if length == 1,
    /// otherwise `None` with `profile_needed = true` (NEVER guessing profile 1!).
    pub fn apply_profile_list(&mut self, info: ProfileInfo) {
        if let Some(active) = info.active
            && info.ids.contains(&active)
        {
            self.selected_profile = Some(active);
            self.profile_needed = false;
        } else if info.ids.len() == 1 {
            self.selected_profile = Some(info.ids[0]);
            self.profile_needed = false;
        } else {
            self.selected_profile = None;
            self.profile_needed = info.ids.len() > 1;
        }
        self.profiles = Some(info);
    }
}

#[derive(Debug, Clone)]
pub enum KeysAction {
    SelectProfile(u8),
    SelectLayer(Layer),
    SelectKey(String),
    FocusKey(String),
    SearchKey(String),
    ToggleModifier { key_name: String, mod_spec: String },
    ToggleCapture,
    CancelCapture,
    CaptureKeyDown { key_name: String, keystroke: gpui::Keystroke },
    CaptureKeyUp { key_name: String, keystroke: gpui::Keystroke },
    SetMacroMode { key_name: String, macro_id: u16, mode: u8, times: u8 },
    StageSet { key_name: String, spec: String, label: String },
    StageReset { key_name: String },
    RemoveStaged(String),
    DiscardAll,
    OpenReview,
    CancelReview,
    ConfirmSave,
    DismissResults,
    RunCheck,
    Reload,
}

fn is_normal_remapped(spec: &str) -> bool {
    let head = spec.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    matches!(
        head.as_str(),
        "razer"
            | "media"
            | "macro"
            | "play-macro"
            | "hold-macro"
            | "toggle-macro"
            | "step-macro"
            | "off"
            | "power"
            | "profile"
            | "dpi"
            | "lighting"
            | "shortcut"
    )
}

pub type KeysHandler = Rc<dyn Fn(KeysAction, &mut Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
pub fn render_keys_view(
    state: &KeysViewState,
    device_name: &str,
    kind: Kind,
    placed: Option<&PlacedDevice>,
    connected: bool,
    search_focus: &FocusHandle,
    capture_focus: &FocusHandle,
    review_focus: &FocusHandle,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: KeysHandler,
) -> gpui::Div {
    let is_mouse = kind == Kind::Mouse;
    let title = if is_mouse { "Buttons" } else { "Keys" };
    let short = short_name(device_name);
    let locked = feature_locked(state.caps.as_ref(), Feature::Keymap);
    let disabled = !connected || locked || state.selected_profile.is_none();

    let a_reload = on_action.clone();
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
                .child(page_title(title, theme))
                .child(scope_badge(PersistenceScope::Device, theme)),
        )
        .child(
            quiet_button("keys-reload", "Reload from device", !connected || state.loading, theme)
                .h(px(30.0))
                .px(px(12.0))
                .on_click(move |_, w, cx| a_reload(KeysAction::Reload, w, cx)),
        );

    let mut content = div().flex().flex_col().gap(px(14.0)).child(header);

    // CheckNotice for experimental/unverified devices
    let a_chk = on_action.clone();
    if let Some(notice) = check_notice(
        state.caps.as_ref(),
        &[Feature::Keymap],
        state.checking,
        state.error.as_deref(),
        theme,
        move |w, cx| a_chk(KeysAction::RunCheck, w, cx),
    ) {
        content = content.child(notice);
    } else if let Some(err) = &state.error {
        content = content.child(outcome_line(err.clone(), true, theme));
    }

    if !connected {
        content = content.child(outcome_line(
            format!("{short} is not connected. Reconnect it to read or change onboard mappings."),
            true,
            theme,
        ));
    }

    // Profile picker + layer segmented control
    let mut controls = div().flex().flex_wrap().items_center().gap(px(12.0));
    if let Some(pinfo) = &state.profiles
        && pinfo.ids.len() > 1
    {
        let mut prof_row = div().flex().items_center().gap(px(6.0)).child(field_label("Onboard profile", theme));
        for &pid in &pinfo.ids {
            let active = state.selected_profile == Some(pid);
            let ap = on_action.clone();
            let suffix = if pinfo.active == Some(pid) { " (active)" } else { "" };
            prof_row = prof_row.child(
                quiet_button(("prof-pick", pid as usize), format!("{pid}{suffix}"), state.saving, theme)
                    .h(px(28.0))
                    .px(px(10.0))
                    .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| ap(KeysAction::SelectProfile(pid), w, cx)),
            );
        }
        controls = controls.child(prof_row);
    }
    if !is_mouse {
        let a_layer = on_action.clone();
        controls = controls.child(segmented_control(
            "keys-layer",
            "Layer",
            &[(Layer::Normal, "Normal"), (Layer::Hypershift, "With Fn held")],
            state.layer,
            theme,
            move |l, w, cx| a_layer(KeysAction::SelectLayer(l), w, cx),
        ));
    }
    content = content.child(controls);

    if state.profile_needed {
        content = content.child(
            section_card(theme)
                .child(section_title("Choose an onboard profile first", theme))
                .child(hint_text(
                    format!(
                        "{short} has multiple onboard profiles and did not report which one is active. Pick a profile above before reading or editing mappings."
                    ),
                    theme,
                )),
        );
        return content;
    }

    // Build cap / button metadata from keymap
    let map = state.active_map();
    let mut fn_changes: Vec<(String, String, GelKind)> = Vec::new();
    let mut cap_infos: HashMap<String, CapInfo> = HashMap::new();
    let mut mouse_regions: Vec<MouseButtonRegion> = Vec::new();

    if let Some(pd) = placed
        && !is_mouse
    {
        for s in &pd.shapes {
            if !s.is_key {
                continue;
            }
            let km = map.values().find(|m| {
                m.name.eq_ignore_ascii_case(&s.name)
                    || state
                        .caps
                        .as_ref()
                        .and_then(|c| c.keys.iter().find(|k| k.id == m.key))
                        .and_then(|k| k.led.as_deref())
                        .is_some_and(|led| led == s.name)
            });
            let Some(m) = km else {
                cap_infos.insert(
                    s.name.clone(),
                    CapInfo { sub: None, gel: None, changed: false, tone: None, fixed: true, label: s.name.clone() },
                );
                continue;
            };
            let staged_edit = state.staged.get(&m.name);
            let spec = staged_edit.map(|e| e.after_spec.clone()).unwrap_or_else(|| m.function.to_string());
            let differs_from_base = match state.layer {
                Layer::Hypershift => state.normal_map.get(&m.name).is_some_and(|n| n.function.to_string() != spec),
                Layer::Normal => is_normal_remapped(&spec),
            };
            let user_edited = staged_edit.is_some();
            let gel = gel_for_spec(&spec, differs_from_base || user_edited, &state.device_id);
            let action_txt = action_name_with_macros(&spec, &m.description, &state.device_id, &state.macros);
            let sub = if differs_from_base || user_edited {
                Some(short_label_for_spec(&spec, &state.device_id))
            } else {
                None
            };
            if state.layer == Layer::Hypershift
                && (differs_from_base || user_edited)
                && let Some(g) = gel
            {
                fn_changes.push((m.name.clone(), action_txt.clone(), g));
            }
            let fixed = spec == "razer 1";
            cap_infos.insert(
                s.name.clone(),
                CapInfo {
                    sub,
                    gel,
                    changed: user_edited,
                    tone: None,
                    fixed,
                    label: format!("{}: {}", friendly_key_name(&m.name), action_txt),
                },
            );
        }
    } else if is_mouse {
        let mut keys_sorted: Vec<&KeyMapping> = map.values().collect();
        keys_sorted.sort_by_key(|m| m.key);
        for m in keys_sorted {
            let staged_edit = state.staged.get(&m.name);
            let spec = staged_edit.map(|e| e.after_spec.clone()).unwrap_or_else(|| m.function.to_string());
            let differs = is_normal_remapped(&spec);
            let user_edited = staged_edit.is_some();
            let gel = gel_for_spec(&spec, differs || user_edited, &state.device_id);
            let action_txt = action_name_with_macros(&spec, &m.description, &state.device_id, &state.macros);
            mouse_regions.push(MouseButtonRegion {
                name: m.name.clone(),
                label: format!("{} · {}", m.name, action_txt),
                gel,
                changed: user_edited,
                selected: state.selected_key.as_deref() == Some(m.name.as_str()),
            });
        }
    }

    // Gel legend strip (Gel Rule: every gel colour named on screen)
    let mut gel_legend = div().flex().flex_wrap().items_center().gap(px(14.0));
    for g in GelKind::ALL {
        gel_legend = gel_legend.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(theme.ink_2)
                .child(div().w(px(10.0)).h(px(14.0)).rounded(px(2.0)).bg(g.color(theme)))
                .child(g.label()),
        );
    }

    // Resolve currently selected key mapping
    let selected_mapping: Option<&KeyMapping> = state.selected_key.as_deref().and_then(|sel| {
        map.get(sel).or_else(|| {
            map.values().find(|m| {
                m.name.eq_ignore_ascii_case(sel)
                    || state
                        .caps
                        .as_ref()
                        .and_then(|c| c.keys.iter().find(|k| k.id == m.key))
                        .and_then(|k| k.led.as_deref())
                        .is_some_and(|led| led == sel)
            })
        })
    });

    // Stage widget (keyboard or mouse diagram)
    let a_sel = on_action.clone();
    let a_foc = on_action.clone();
    let mut stage = div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(12.0));
    if is_mouse {
        if let Some(art) = mouse_art(&state.device_id) {
            stage =
                stage.child(section_card(theme).child(mouse_diagram(art, mouse_regions, theme, move |name, w, cx| {
                    a_sel(KeysAction::SelectKey(name), w, cx);
                })));
        } else {
            let mut list = section_card(theme);
            for (idx, r) in mouse_regions.into_iter().enumerate() {
                let name = r.name.clone();
                let a = on_action.clone();
                list = list.child(
                    quiet_button(("mbtn-fallback", idx), r.label, false, theme)
                        .on_click(move |_, w, cx| a(KeysAction::SelectKey(name.clone()), w, cx)),
                );
            }
            stage = stage.child(list);
        }
    } else if let Some(pd) = placed {
        let board_w = (viewport_w - 600.0).clamp(480.0, 820.0);
        let selected_shape = selected_mapping.and_then(|m| {
            state
                .caps
                .as_ref()
                .and_then(|c| c.keys.iter().find(|k| k.id == m.key))
                .and_then(|k| k.led.as_deref())
                .or(Some(m.name.as_str()))
        });
        stage = stage
            .child(section_card(theme).overflow_hidden().child(keyboard_diagram(
                pd,
                &cap_infos,
                selected_shape,
                state.focused_key.as_deref(),
                board_w,
                theme,
                move |name, w, cx| a_sel(KeysAction::SelectKey(name), w, cx),
                move |name, w, cx| a_foc(KeysAction::FocusKey(name), w, cx),
            )))
            .child(gel_legend);

        if state.layer == Layer::Hypershift && !fn_changes.is_empty() {
            let mut fn_list = section_card(theme).child(section_title("What Fn changes", theme));
            fn_changes.sort_by(|a, b| a.0.cmp(&b.0));
            for (idx, (kname, act, gel)) in fn_changes.into_iter().enumerate() {
                let a_jump = on_action.clone();
                let k_jump = kname.clone();
                fn_list = fn_list.child(
                    div()
                        .id(("fn-change-row", idx))
                        .role(Role::Button)
                        .aria_label(format!("{kname}: {act}, {}", gel.label()))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(RADIUS_MD))
                        .bg(theme.raised)
                        .on_click(move |_, w, cx| a_jump(KeysAction::SelectKey(k_jump.clone()), w, cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .min_w(px(46.0))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.ink)
                                        .child(kname),
                                )
                                .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(act)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(12.0))
                                .text_color(theme.ink_3)
                                .child(div().w(px(9.0)).h(px(13.0)).rounded(px(2.0)).bg(gel.color(theme)))
                                .child(gel.label()),
                        ),
                );
            }
            stage = stage.child(fn_list);
        }
    } else {
        stage = stage.child(section_card(theme).child(hint_text(
            if state.loading { "Reading mappings from the device…" } else { "No layout preview for this device." },
            theme,
        )));
    }

    // Details panel with searchable grouped action picker
    let mut panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(320.0)))
        .flex_shrink_0()
        .overflow_hidden();

    if let Some(m) = selected_mapping {
        let cur_spec = m.function.to_string();
        let effective_spec =
            state.staged.get(&m.name).map(|e| e.after_spec.clone()).unwrap_or_else(|| cur_spec.clone());
        let cur_label = action_name_with_macros(&cur_spec, &m.description, &state.device_id, &state.macros);
        let staged_label = state.staged.get(&m.name).map(|e| e.after_desc.clone());
        let features = state.caps.as_ref().map(|c| c.features.as_slice()).unwrap_or(&[]);
        let options = build_action_options(features, is_mouse, &state.macros);
        let q = state.search.trim().to_ascii_lowercase();
        let filtered: Vec<_> =
            options.into_iter().filter(|o| q.is_empty() || o.search_text.contains(&q)).take(48).collect();

        let search_buf = state.search.clone();
        let a_search = on_action.clone();
        let a_reset = on_action.clone();
        let a_cap_tog = on_action.clone();
        let a_cap_can = on_action.clone();
        let a_cap_down = on_action.clone();
        let a_cap_up = on_action.clone();
        let reset_name = m.name.clone();
        let cap_kname = m.name.clone();
        let cap_up_kname = m.name.clone();
        let mods_catalog = modifiers_catalog();

        // 8-modifier toggle grid (Left row + Right row) matching PR #75
        let mut left_mods_row = div().flex().flex_wrap().gap(px(4.0));
        let mut right_mods_row = div().flex().flex_wrap().gap(px(4.0));
        for (mi, mm) in mods_catalog.iter().enumerate() {
            let active = state.draft_mods.iter().any(|x| x == mm.spec);
            let a_mod = on_action.clone();
            let kname = m.name.clone();
            let mod_spec = mm.spec.to_string();
            let btn = quiet_button(("key-mod", mi), mm.label, disabled || state.saving, theme)
                .h(px(26.0))
                .px(px(7.0))
                .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                .on_click(move |_, w, cx| {
                    a_mod(KeysAction::ToggleModifier { key_name: kname.clone(), mod_spec: mod_spec.clone() }, w, cx);
                });
            if mm.side == "left" {
                left_mods_row = left_mods_row.child(btn);
            } else {
                right_mods_row = right_mods_row.child(btn);
            }
        }

        // Macro playback mode selector when editing a macro binding
        let macro_panel = parse_macro_spec(&effective_spec).map(|(mid, mode, times)| {
            let a_mm = on_action.clone();
            let a_dec = on_action.clone();
            let a_inc = on_action.clone();
            let kn_mm = m.name.clone();
            let kn_dec = m.name.clone();
            let kn_inc = m.name.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(RADIUS_MD))
                .bg(theme.raised)
                .border_1()
                .border_color(theme.seam)
                .child(field_label("Macro playback", theme))
                .child(segmented_control(
                    "keys-macro-mode",
                    "Macro playback mode",
                    &[(3u8, "Repeat"), (4u8, "Hold"), (5u8, "Toggle"), (15u8, "Step")],
                    mode,
                    theme,
                    move |next_mode, w, cx| {
                        a_mm(
                            KeysAction::SetMacroMode { key_name: kn_mm.clone(), macro_id: mid, mode: next_mode, times },
                            w,
                            cx,
                        );
                    },
                ))
                .when(mode == 3, |s| {
                    s.child(
                        div().flex().items_center().justify_between().child(field_label("Times", theme)).child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    quiet_button("macro-times-dec", "−", times <= 1 || disabled, theme)
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .px(px(0.0))
                                        .on_click(move |_, w, cx| {
                                            a_dec(
                                                KeysAction::SetMacroMode {
                                                    key_name: kn_dec.clone(),
                                                    macro_id: mid,
                                                    mode: 3,
                                                    times: times.saturating_sub(1).max(1),
                                                },
                                                w,
                                                cx,
                                            );
                                        }),
                                )
                                .child(
                                    div()
                                        .min_w(px(24.0))
                                        .flex()
                                        .justify_center()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.ink)
                                        .child(times.to_string()),
                                )
                                .child(
                                    quiet_button("macro-times-inc", "+", times == u8::MAX || disabled, theme)
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .px(px(0.0))
                                        .on_click(move |_, w, cx| {
                                            a_inc(
                                                KeysAction::SetMacroMode {
                                                    key_name: kn_inc.clone(),
                                                    macro_id: mid,
                                                    mode: 3,
                                                    times: times.saturating_add(1),
                                                },
                                                w,
                                                cx,
                                            );
                                        }),
                                ),
                        ),
                    )
                })
        });

        let capturing = state.capturing;
        let select = theme.select;
        panel = panel
            .child(section_title(friendly_key_name(&m.name), theme))
            .child(field_label(format!("On device: {cur_label}"), theme))
            .when_some(staged_label, |s, sl| {
                s.child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.ink)
                        .child(format!("Staged: {sl}")),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(field_label("Modifiers", theme))
                    .child(left_mods_row)
                    .child(right_mods_row),
            )
            .child(
                div().flex().items_center().gap(px(6.0)).child(
                    quiet_button(
                        "keys-capture-btn",
                        if capturing { "Cancel capture" } else { "Press a shortcut" },
                        disabled || state.saving,
                        theme,
                    )
                    .h(px(28.0))
                    .px(px(10.0))
                    .when(capturing, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| a_cap_tog(KeysAction::ToggleCapture, w, cx)),
                ),
            )
            .when(capturing, |s| {
                s.child(
                    div()
                        .id("keys-capture-box")
                        .role(Role::Group)
                        .aria_label("Press a shortcut to stage it")
                        .track_focus(capture_focus)
                        .p(px(10.0))
                        .rounded(px(RADIUS_MD))
                        .border_2()
                        .border_color(select)
                        .bg(theme.raised)
                        .text_size(px(12.0))
                        .text_color(theme.ink)
                        .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                            cx.stop_propagation();
                            if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                                a_cap_can(KeysAction::CancelCapture, w, cx);
                            } else {
                                a_cap_down(
                                    KeysAction::CaptureKeyDown {
                                        key_name: cap_kname.clone(),
                                        keystroke: ev.keystroke.clone(),
                                    },
                                    w,
                                    cx,
                                );
                            }
                        })
                        .on_key_up(move |ev: &KeyUpEvent, w, cx| {
                            if ev.keystroke.key.eq_ignore_ascii_case("printscreen") {
                                cx.stop_propagation();
                                a_cap_up(
                                    KeysAction::CaptureKeyUp {
                                        key_name: cap_up_kname.clone(),
                                        keystroke: ev.keystroke.clone(),
                                    },
                                    w,
                                    cx,
                                );
                            }
                        })
                        .child("Press any shortcut now. Esc cancels. Window-local only."),
                )
            })
            .when_some(state.capture_error.clone(), |s, err| s.child(outcome_line(err, true, theme)))
            .when_some(macro_panel, |s, mp| s.child(mp))
            .child(text_input_box(
                "keys-search",
                "Search actions",
                "Search keys or actions…",
                &state.search,
                search_focus,
                theme,
                move |ev, w, cx| {
                    let mut next = search_buf.clone();
                    if apply_text_key(&mut next, ev) {
                        cx.stop_propagation();
                        a_search(KeysAction::SearchKey(next), w, cx);
                    }
                },
            ));

        let mut list = div().id("keys-action-list").flex().flex_col().gap(px(4.0)).max_h(px(260.0)).overflow_y_scroll();
        let mut last_group = "";
        for (idx, opt) in filtered.into_iter().enumerate() {
            if opt.group != last_group {
                last_group = opt.group;
                list = list.child(div().pt(px(6.0)).child(field_label(opt.group, theme)));
            }
            let a_opt = on_action.clone();
            let kname = m.name.clone();
            let spec = opt.spec.clone();
            let lbl = opt.label.clone();
            list = list.child(
                quiet_button(("action-opt", idx), opt.label, disabled || state.saving, theme)
                    .h(px(30.0))
                    .justify_start()
                    .px(px(10.0))
                    .on_click(move |_, w, cx| {
                        a_opt(
                            KeysAction::StageSet { key_name: kname.clone(), spec: spec.clone(), label: lbl.clone() },
                            w,
                            cx,
                        );
                    }),
            );
        }
        panel = panel.child(list).child(
            quiet_button("keys-stage-reset", "Restore original", disabled || state.saving, theme)
                .on_click(move |_, w, cx| a_reset(KeysAction::StageReset { key_name: reset_name.clone() }, w, cx)),
        );
    } else {
        panel = panel.child(section_title("Pick a key or button", theme)).child(hint_text(
            "Select a key or button to inspect what it holds on the device and stage a change.",
            theme,
        ));
    }

    let body = if viewport_w < STACK_BREAKPOINT {
        div().flex().flex_col().gap(px(16.0)).child(stage).child(panel)
    } else {
        div().flex().flex_row().items_start().gap(px(18.0)).child(stage).child(panel)
    };
    content = content.child(body);

    // Sticky WriteReviewDrawer
    let items = state.staged_items();
    let a_rm = on_action.clone();
    let a_disc = on_action.clone();
    let a_open = on_action.clone();
    let a_can = on_action.clone();
    let a_conf = on_action.clone();
    let a_dim = on_action;
    if let Some(drawer) = write_review_drawer(
        short,
        &items,
        state.results.as_deref(),
        disabled,
        state.saving,
        Some(review_focus),
        &state.drawer,
        theme,
        move |id, w, cx| a_rm(KeysAction::RemoveStaged(id), w, cx),
        move |w, cx| a_disc(KeysAction::DiscardAll, w, cx),
        move |w, cx| a_open(KeysAction::OpenReview, w, cx),
        move |w, cx| a_can(KeysAction::CancelReview, w, cx),
        move |w, cx| a_conf(KeysAction::ConfirmSave, w, cx),
        move |w, cx| a_dim(KeysAction::DismissResults, w, cx),
    ) {
        content = content.child(drawer);
    }

    let _ = Function::Off;
    let _ = (capture_gpui_keystroke, format_key_spec, format_macro_spec);
    content
}
