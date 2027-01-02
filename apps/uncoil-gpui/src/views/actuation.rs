//! Device → Actuation view (PR #69 parity): onboard press-depth configuration for Analog Optical
//! Gen-2 keyboards (e.g. Huntsman V3 Pro Low-profile TKL 8KHz, capped strictly at `max_tenths = 27`).
//! Enforces `CheckNotice` gating, explicit profile pinning, mode-based outlier detection,
//! `oklab` depth shading, frozen two-step `WriteButton` confirmation, and read-back verification.

use gpui::{FontWeight, ParentElement, Styled, Window, div, prelude::*, px};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;
use uncoil_core::features::Feature;
use uncoil_core::ipc::{ActuationDump, Capabilities, KeyActuation};
use uncoil_core::layout::PlacedDevice;

use crate::art::catalog::{key_title, legend_for};
use crate::battery::short_name;
use crate::components::check_notice::{check_notice, feature_locked};
use crate::components::keyboard_diagram::{CapInfo, keyboard_diagram_multi};
use crate::components::primitives::{
    PersistenceScope, field_label, hint_text, outcome_line, page_title, quiet_button, scope_badge, section_card,
    section_title, segmented_control, slider_row,
};
use crate::components::write_button::{WriteButtonState, write_button};
use crate::theme::{GelKind, RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActuationScope {
    All,
    PerKey,
}

#[derive(Debug, Clone)]
pub struct ActuationViewState {
    pub device_id: String,
    pub caps: Option<Capabilities>,
    pub dump: Option<ActuationDump>,
    pub selected_profile: Option<u8>,
    pub scope: ActuationScope,
    pub selected_ids: BTreeSet<u8>,
    pub draft_tenths: u8,
    pub picked: bool,
    pub save_btn: WriteButtonState,
    pub restore_btn: WriteButtonState,
    pub loading: bool,
    pub checking: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub outcome: Option<(String, bool)>,
}

impl ActuationViewState {
    pub fn for_device(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            caps: None,
            dump: None,
            selected_profile: None,
            scope: ActuationScope::All,
            selected_ids: BTreeSet::new(),
            draft_tenths: 12,
            picked: false,
            save_btn: WriteButtonState::default(),
            restore_btn: WriteButtonState::default(),
            loading: false,
            checking: false,
            busy: false,
            error: None,
            outcome: None,
        }
    }

    pub fn min_tenths(&self) -> u8 {
        self.caps.as_ref().and_then(|c| c.actuation.as_ref()).map(|a| a.min_tenths).unwrap_or(1)
    }

    pub fn max_tenths(&self) -> u8 {
        self.caps.as_ref().and_then(|c| c.actuation.as_ref()).map(|a| a.max_tenths).unwrap_or(27)
    }

    pub fn step_tenths(&self) -> u8 {
        self.caps.as_ref().and_then(|c| c.actuation.as_ref()).map(|a| a.step_tenths.max(1)).unwrap_or(1)
    }

    pub fn default_tenths(&self) -> u8 {
        self.caps.as_ref().and_then(|c| c.actuation.as_ref()).map(|a| a.default_tenths).unwrap_or(12)
    }

    pub fn target_rows(&self) -> Vec<&KeyActuation> {
        let Some(dump) = &self.dump else { return Vec::new() };
        match self.scope {
            ActuationScope::All => dump.keys.iter().collect(),
            ActuationScope::PerKey => dump.keys.iter().filter(|k| self.selected_ids.contains(&k.key)).collect(),
        }
    }

    pub fn restorable_count(&self) -> usize {
        self.target_rows().iter().filter(|k| k.has_original && !k.ambiguous_original).count()
    }

    pub fn snapshot_key(&self, connected: bool) -> String {
        let locked = feature_locked(self.caps.as_ref(), Feature::Actuation);
        let ids: Vec<String> = self.selected_ids.iter().map(u8::to_string).collect();
        format!(
            "{}|conn={connected}|prof={:?}|scope={:?}|ids={}|t={}|lock={locked}",
            self.device_id,
            self.selected_profile,
            self.scope,
            ids.join(","),
            self.draft_tenths
        )
    }

    pub fn sync_buttons(&mut self, connected: bool) {
        let locked = feature_locked(self.caps.as_ref(), Feature::Actuation);
        let disabled = !connected || locked || self.dump.is_none();
        let snap = self.snapshot_key(connected);
        self.save_btn.sync(disabled, self.busy, Some(&snap));
        self.restore_btn.sync(disabled || self.restorable_count() == 0, self.busy, Some(&snap));
    }

    pub fn sync_draft_from_target(&mut self) {
        let lo = self.min_tenths();
        let hi = self.max_tenths();
        let first_tenths = self.target_rows().first().map(|f| f.press_tenths);
        self.picked = false;
        if let Some(t) = first_tenths {
            self.draft_tenths = t.clamp(lo, hi);
        }
    }
}

pub fn format_tenths_num(t: u8) -> String {
    format!("{}.{}", t / 10, t % 10)
}

pub fn format_tenths_mm(t: u8) -> String {
    format!("{} mm", format_tenths_num(t))
}

/// Most common press depth across the board; ties pick the smaller value (matching `ActuationView.svelte`).
pub fn mode_tenths(rows: &[KeyActuation], fallback: u8) -> u8 {
    if rows.is_empty() {
        return fallback;
    }
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    for k in rows {
        *counts.entry(k.press_tenths).or_default() += 1;
    }
    let mut best = rows[0].press_tenths;
    let mut best_count = 0usize;
    for (val, count) in counts {
        if count > best_count || (count == best_count && val < best) {
            best = val;
            best_count = count;
        }
    }
    best
}

pub fn key_display_name(k: &KeyActuation) -> String {
    if let Some(led) = k.led.as_deref() {
        let l = legend_for(led);
        if l.is_empty() { "Space".into() } else { l.to_string() }
    } else {
        key_title(&k.name)
    }
}

#[derive(Debug, Clone)]
pub enum ActuationAction {
    Reload,
    RunCheck,
    SelectProfile(u8),
    SetScope(ActuationScope),
    ToggleKeyShape(String),
    SelectOutlier(u8),
    SetDraftTenths(u8),
    OpenSave,
    CancelSave,
    ConfirmSave,
    OpenRestore,
    CancelRestore,
    ConfirmRestore,
}

pub type ActuationHandler = Rc<dyn Fn(ActuationAction, &mut Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
pub fn render_actuation_view(
    state: &ActuationViewState,
    device_name: &str,
    placed: Option<&PlacedDevice>,
    connected: bool,
    save_focus: &gpui::FocusHandle,
    restore_focus: &gpui::FocusHandle,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: ActuationHandler,
) -> gpui::Div {
    let short = short_name(device_name);
    let locked = feature_locked(state.caps.as_ref(), Feature::Actuation);
    let min_t = state.min_tenths();
    let max_t = state.max_tenths();
    let step_t = state.step_tenths();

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
                .child(page_title("Actuation", theme))
                .child(scope_badge(PersistenceScope::Device, theme)),
        )
        .child(
            quiet_button("act-reload", "Reload from device", !connected || state.loading, theme)
                .h(px(30.0))
                .px(px(12.0))
                .on_click(move |_, w, cx| a_reload(ActuationAction::Reload, w, cx)),
        );

    let mut content = div().flex().flex_col().gap(px(14.0)).child(header);

    let a_chk = on_action.clone();
    if let Some(notice) = check_notice(
        state.caps.as_ref(),
        &[Feature::Actuation],
        state.checking,
        state.error.as_deref(),
        theme,
        move |w, cx| a_chk(ActuationAction::RunCheck, w, cx),
    ) {
        content = content.child(notice);
    } else if let Some(err) = &state.error {
        content = content.child(outcome_line(err.clone(), true, theme));
    }

    if !connected {
        content = content.child(outcome_line(
            format!("{short} is not connected. Reconnect it to read or change actuation points."),
            true,
            theme,
        ));
    }

    let rows: &[KeyActuation] = state.dump.as_ref().map(|d| d.keys.as_slice()).unwrap_or(&[]);
    let mode = mode_tenths(rows, state.default_tenths());
    let outliers: Vec<&KeyActuation> = rows.iter().filter(|k| k.press_tenths != mode).collect();

    // Controls row: profiles + All keys / Per key
    let mut controls = div().flex().flex_wrap().items_center().gap(px(12.0));
    if let Some(dump) = &state.dump
        && dump.profiles.len() > 1
    {
        let mut prof_row = div().flex().items_center().gap(px(6.0)).child(field_label("Onboard profile", theme));
        for &pid in &dump.profiles {
            let active = dump.profile == pid;
            let ap = on_action.clone();
            let suffix = if dump.active_profile == Some(pid) { " (active)" } else { "" };
            prof_row = prof_row.child(
                quiet_button(("act-prof", pid as usize), format!("{pid}{suffix}"), state.busy, theme)
                    .h(px(28.0))
                    .px(px(10.0))
                    .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| ap(ActuationAction::SelectProfile(pid), w, cx)),
            );
        }
        controls = controls.child(prof_row);
    }
    let a_scope = on_action.clone();
    controls = controls.child(segmented_control(
        "act-scope",
        "Keys to change",
        &[(ActuationScope::All, "All keys"), (ActuationScope::PerKey, "Per key")],
        state.scope,
        theme,
        move |s, w, cx| a_scope(ActuationAction::SetScope(s), w, cx),
    ));
    content = content.child(controls);

    // Keyboard diagram with oklab depth shading and mode-outlier gel tabs
    let mut cap_infos: std::collections::HashMap<String, CapInfo> = std::collections::HashMap::new();
    let mut selected_shapes: HashSet<String> = HashSet::new();
    let span = f32::from(max_t.saturating_sub(min_t)).max(1.0);
    if let Some(pd) = placed {
        for s in &pd.shapes {
            if !s.is_key {
                continue;
            }
            let row = rows.iter().find(|k| k.led.as_deref() == Some(s.name.as_str()));
            let Some(k) = row else {
                cap_infos.insert(
                    s.name.clone(),
                    CapInfo { sub: None, gel: None, changed: false, tone: None, fixed: true, label: s.name.clone() },
                );
                continue;
            };
            let differs = k.press_tenths != mode;
            let tone = (f32::from(k.press_tenths.saturating_sub(min_t)) / span).clamp(0.0, 1.0);
            if state.scope == ActuationScope::PerKey && state.selected_ids.contains(&k.key) {
                selected_shapes.insert(s.name.clone());
            }
            let lbl = format!(
                "{}: {}{}",
                key_display_name(k),
                format_tenths_mm(k.press_tenths),
                if differs { " (differs from most keys)" } else { "" }
            );
            cap_infos.insert(
                s.name.clone(),
                CapInfo {
                    sub: Some(format_tenths_num(k.press_tenths)),
                    gel: differs.then_some(GelKind::Yours),
                    changed: k.has_original,
                    tone: Some(tone),
                    fixed: false,
                    label: lbl,
                },
            );
        }
    }

    let mut stage = div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(12.0));
    if let Some(pd) = placed
        && !rows.is_empty()
    {
        let board_w = (viewport_w - 600.0).clamp(480.0, 820.0);
        let a_key = on_action.clone();
        stage = stage
            .child(section_card(theme).overflow_hidden().child(keyboard_diagram_multi(
                pd,
                &cap_infos,
                Some(&selected_shapes),
                None,
                board_w,
                true,
                theme,
                move |shape, w, cx| a_key(ActuationAction::ToggleKeyShape(shape), w, cx),
                |_, _, _| {},
            )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.0))
                    .text_size(px(12.0))
                    .text_color(theme.ink_2)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(10.0)).h(px(14.0)).rounded(px(2.0)).bg(GelKind::Yours.color(theme)))
                            .child(format!("Differs from most keys ({})", format_tenths_mm(mode))),
                    )
                    .child(hint_text("Darker caps actuate deeper. Click a key to select it in Per key mode.", theme)),
            );
    } else {
        stage = stage.child(section_card(theme).child(hint_text(
            if state.loading {
                "Reading actuation points from the keyboard…"
            } else {
                "Connect the keyboard to view and adjust actuation points."
            },
            theme,
        )));
    }

    if !outliers.is_empty() {
        let mut chips = div().flex().flex_wrap().gap(px(6.0));
        for (idx, k) in outliers.iter().enumerate() {
            let kid = k.key;
            let ao = on_action.clone();
            let active = state.scope == ActuationScope::PerKey && state.selected_ids.contains(&kid);
            chips = chips.child(
                quiet_button(
                    ("act-outlier", idx),
                    format!("{} · {}", key_display_name(k), format_tenths_mm(k.press_tenths)),
                    false,
                    theme,
                )
                .h(px(26.0))
                .px(px(10.0))
                .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                .on_click(move |_, w, cx| ao(ActuationAction::SelectOutlier(kid), w, cx)),
            );
        }
        stage = stage.child(
            section_card(theme)
                .child(section_title(format!("Differs from most keys ({})", outliers.len()), theme))
                .child(chips),
        );
    }

    // Right inspector panel
    let targets = state.target_rows();
    let target_vals: BTreeSet<u8> = targets.iter().map(|k| k.press_tenths).collect();
    let is_mixed = target_vals.len() > 1;
    let current_label = if targets.is_empty() {
        "None selected".to_string()
    } else if is_mixed {
        let lo = *target_vals.first().unwrap();
        let hi = *target_vals.last().unwrap();
        format!("Mixed ({}–{})", format_tenths_num(lo), format_tenths_mm(hi))
    } else {
        format_tenths_mm(*target_vals.first().unwrap())
    };
    let over_ceiling = target_vals.iter().any(|&v| v > max_t);
    let ambiguous_count = targets.iter().filter(|k| k.ambiguous_original).count();
    let restorable_count = state.restorable_count();
    let target_title = match state.scope {
        ActuationScope::All => format!("All {} keys", rows.len()),
        ActuationScope::PerKey if targets.is_empty() => "No keys selected".into(),
        ActuationScope::PerKey if targets.len() == 1 => key_display_name(targets[0]),
        ActuationScope::PerKey => format!("{} keys selected", targets.len()),
    };
    let dirty = !targets.is_empty()
        && (!is_mixed || state.picked)
        && targets.iter().any(|k| k.press_tenths != state.draft_tenths);
    let disabled = !connected || locked || state.dump.is_none();
    let snap = state.snapshot_key(connected);
    let profile_num = state.dump.as_ref().map(|d| d.profile).or(state.selected_profile).unwrap_or(1);
    let travel_frac = (f32::from(state.draft_tenths) / f32::from(max_t.max(1))).clamp(0.0, 1.0);

    let save_warning = format!(
        "Saves {} to {} on Profile {profile_num} in the keyboard's onboard memory. Restore original undoes keys changed by uncoil.",
        format_tenths_mm(state.draft_tenths),
        if state.scope == ActuationScope::All {
            format!("all {} keys", rows.len())
        } else {
            format!("{} selected key(s)", targets.len())
        }
    );
    let restore_warning = format!(
        "Restores {restorable_count} key(s) on Profile {profile_num} to their exact recorded original values. Keys uncoil never changed stay untouched."
    );

    let a_slider = on_action.clone();
    let a_save_open = on_action.clone();
    let a_save_can = on_action.clone();
    let a_save_ok = on_action.clone();
    let a_res_open = on_action.clone();
    let a_res_can = on_action.clone();
    let a_res_ok = on_action;

    let min_lbl = format_tenths_mm(min_t);
    let max_lbl = format_tenths_mm(max_t);
    let panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(320.0)))
        .flex_shrink_0()
        .overflow_hidden()
        .child(section_title(target_title, theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.5))
                .child(div().text_color(theme.ink_3).child("On keyboard"))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(theme.ink).child(current_label)),
        )
        .when(over_ceiling, |s| {
            s.child(outcome_line(
                format!("One or more keys currently exceed the safe writable ceiling ({max_lbl}). Saving clamps to {max_lbl}."),
                true,
                theme,
            ))
        })
        .when(ambiguous_count > 0, |s| {
            s.child(hint_text(
                format!("{ambiguous_count} key(s) have ambiguous journal history and will not be overwritten by Restore original."),
                theme,
            ))
        })
        .child(slider_row(
            "act-depth",
            "Actuation depth",
            format_tenths_mm(state.draft_tenths),
            f32::from(min_t),
            f32::from(max_t),
            f32::from(step_t),
            f32::from(state.draft_tenths),
            None,
            disabled || targets.is_empty(),
            theme,
            move |v, w, cx| a_slider(ActuationAction::SetDraftTenths(v.round().clamp(f32::from(min_t), f32::from(max_t)) as u8), w, cx),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .text_color(theme.ink_3)
                        .child(format!("Hair-trigger ({min_lbl})"))
                        .child(format!("Deep ({max_lbl})")),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(10.0))
                        .rounded(px(RADIUS_MD))
                        .bg(theme.surface_3)
                        .border_1()
                        .border_color(theme.seam)
                        .overflow_hidden()
                        .child(div().h_full().w(gpui::relative(travel_frac)).bg(theme.ink)),
                ),
        )
        .child(write_button(
            "act-save-btn",
            "Save to keyboard".into(),
            save_warning,
            Some(format!("Profile {profile_num} · {}", format_tenths_mm(state.draft_tenths))),
            Some(snap.clone()),
            disabled || !dirty,
            state.busy,
            Some(save_focus),
            &state.save_btn,
            theme,
            move |_, _, _, w, cx| a_save_open(ActuationAction::OpenSave, w, cx),
            move |w, cx| a_save_can(ActuationAction::CancelSave, w, cx),
            move |w, cx| a_save_ok(ActuationAction::ConfirmSave, w, cx),
        ))
        .when(restorable_count > 0, |s| {
            s.child(write_button(
                "act-restore-btn",
                format!("Restore original ({restorable_count})"),
                restore_warning,
                Some(format!("Profile {profile_num}")),
                Some(snap),
                disabled,
                state.busy,
                Some(restore_focus),
                &state.restore_btn,
                theme,
                move |_, _, _, w, cx| a_res_open(ActuationAction::OpenRestore, w, cx),
                move |w, cx| a_res_can(ActuationAction::CancelRestore, w, cx),
                move |w, cx| a_res_ok(ActuationAction::ConfirmRestore, w, cx),
            ))
        })
        .when_some(state.outcome.clone(), |s, (txt, bad)| s.child(outcome_line(txt, bad, theme)));

    let body = if viewport_w < STACK_BREAKPOINT {
        div().flex().flex_col().gap(px(16.0)).child(stage).child(panel)
    } else {
        div().flex().flex_row().items_start().gap(px(18.0)).child(stage).child(panel)
    };
    content.child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uncoil_core::features::actuation::ActuationThreshold;

    fn row(key: u8, press_tenths: u8) -> KeyActuation {
        KeyActuation {
            profile: 1,
            key,
            name: format!("K{key}"),
            led: None,
            threshold: ActuationThreshold { release_raw: 1000, press_raw: u16::from(press_tenths) * 1638 },
            press_tenths,
            release_tenths: press_tenths.saturating_sub(1),
            has_original: false,
            original_press_tenths: None,
            ambiguous_original: false,
        }
    }

    #[test]
    fn mode_tenths_picks_most_common_and_smallest_on_tie() {
        assert_eq!(mode_tenths(&[], 12), 12);
        assert_eq!(mode_tenths(&[row(1, 15), row(2, 12), row(3, 12)], 10), 12);
        assert_eq!(mode_tenths(&[row(1, 18), row(2, 12)], 10), 12);
        assert_eq!(format_tenths_mm(27), "2.7 mm");
        assert_eq!(format_tenths_num(1), "0.1");
    }

    #[test]
    fn actuation_write_buttons_cancel_on_selection_or_depth_change() {
        let mut st = ActuationViewState::for_device("kb");
        st.dump =
            Some(ActuationDump { profile: 1, active_profile: Some(1), profiles: vec![1], keys: vec![row(1, 12)] });
        let snap1 = st.snapshot_key(true);
        assert!(st.save_btn.open(false, false, Some("Profile 1".into()), "Save".into(), Some(snap1)));
        st.draft_tenths = 15;
        st.sync_buttons(true);
        assert!(!st.save_btn.asking);
    }
}
