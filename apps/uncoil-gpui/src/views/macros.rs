//! Device → Macros view (PR #68 parity): manage onboard macros with live step syntax validation,
//! window-local key recorder (auto-stops after 5 s inactivity, never listens globally), storage
//! readout, and frozen two-step `WriteButton` confirmation for Create, Replace, and Delete.

use gpui::{
    FocusHandle, FontWeight, KeyDownEvent, KeyUpEvent, ParentElement, Role, Styled, Window, div, prelude::*, px,
};
use std::collections::BTreeSet;
use std::rc::Rc;
use uncoil_core::device::Kind;
use uncoil_core::features::Feature;
use uncoil_core::features::macros::{MAX_NAME, parse_steps};
use uncoil_core::ipc::{Capabilities, MacroEntry, MacroList};

use crate::art::catalog::gpui_key_to_hid_usage;
use crate::battery::short_name;
use crate::components::check_notice::{check_notice, feature_locked};
use crate::components::primitives::{
    PersistenceScope, apply_text_key, field_label, hint_text, outcome_line, page_title, quiet_button, scope_badge,
    section_card, section_title, text_input_box,
};
use crate::components::write_button::{WriteButtonState, write_button};
use crate::theme::{RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};

pub const RECORD_IDLE_SECS: u64 = 5;

/// Convert comma-separated daemon step text into one-step-per-line editor text.
pub fn to_lines(steps: &str) -> String {
    steps.split(", ").collect::<Vec<_>>().join("\n")
}

/// Pure key-event recorder matching `apps/uncoil/src/lib/macros.ts`.
#[derive(Debug, Clone, Default)]
pub struct MacroRecorder {
    events: Vec<(bool, String)>,
    held: Vec<String>,
    held_set: BTreeSet<String>,
}

impl MacroRecorder {
    pub fn key(&mut self, down: bool, key: &str) -> Vec<String> {
        let already = self.held_set.contains(key);
        if already == down {
            return Vec::new();
        }
        if down {
            self.held.push(key.to_string());
            self.held_set.insert(key.to_string());
        } else {
            self.held.retain(|k| k != key);
            self.held_set.remove(key);
        }
        self.events.push((down, key.to_string()));
        if self.held.is_empty() { self.flush() } else { Vec::new() }
    }

    pub fn stop(&mut self) -> Vec<String> {
        let remaining: Vec<String> = self.held.drain(..).rev().collect();
        self.held_set.clear();
        for k in remaining {
            self.events.push((false, k));
        }
        self.flush()
    }

    fn flush(&mut self) -> Vec<String> {
        if self.events.is_empty() {
            return Vec::new();
        }
        let ev = std::mem::take(&mut self.events);
        let downs = ev.iter().position(|(d, _)| !*d).unwrap_or(ev.len());
        if downs * 2 == ev.len() {
            let chord = ev[..downs].iter().map(|(_, k)| k.as_str()).collect::<Vec<_>>().join("+");
            return vec![format!("tap {chord}")];
        }
        let mut out = Vec::new();
        for (i, (d, k)) in ev.into_iter().enumerate() {
            if i > 0 {
                out.push("wait 20".into());
            }
            out.push(format!("{} {k}", if d { "down" } else { "up" }));
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct MacrosViewState {
    pub device_id: String,
    pub caps: Option<Capabilities>,
    pub list: Option<MacroList>,
    pub open: Option<MacroEntry>,
    pub name: String,
    pub steps: String,
    pub recording: bool,
    pub recorder: MacroRecorder,
    pub save_btn: WriteButtonState,
    pub delete_btn: WriteButtonState,
    pub loading: bool,
    pub checking: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub outcome: Option<(String, bool)>,
}

impl MacrosViewState {
    pub fn for_device(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            caps: None,
            list: None,
            open: None,
            name: String::new(),
            steps: String::new(),
            recording: false,
            recorder: MacroRecorder::default(),
            save_btn: WriteButtonState::default(),
            delete_btn: WriteButtonState::default(),
            loading: false,
            checking: false,
            busy: false,
            error: None,
            outcome: None,
        }
    }

    pub fn load_entry(&mut self, entry: Option<MacroEntry>) {
        self.stop_recording();
        self.name = entry.as_ref().map(|e| e.name.clone()).unwrap_or_default();
        self.steps = entry.as_ref().and_then(|e| e.steps.as_deref()).map(to_lines).unwrap_or_default();
        self.open = entry;
    }

    pub fn append_lines(&mut self, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let mut combined = self.steps.trim_end().to_string();
        for l in lines {
            if !combined.is_empty() {
                combined.push('\n');
            }
            combined.push_str(l);
        }
        self.steps = combined;
    }

    pub fn stop_recording(&mut self) {
        if self.recording {
            let tail = self.recorder.stop();
            self.append_lines(&tail);
            self.recording = false;
        }
    }

    pub fn step_validation_error(&self) -> Option<String> {
        let trimmed = self.steps.trim();
        if trimmed.is_empty() {
            return None;
        }
        parse_steps(trimmed).err().map(|e| format!("{e}"))
    }

    pub fn is_dirty(&self) -> bool {
        let n = self.name.trim();
        let s = self.steps.trim();
        if n.is_empty() || s.is_empty() || self.step_validation_error().is_some() {
            return false;
        }
        match &self.open {
            None => true,
            Some(e) => n != e.name || s != to_lines(e.steps.as_deref().unwrap_or("")),
        }
    }

    pub fn snapshot_key(&self, connected: bool) -> String {
        let locked = feature_locked(self.caps.as_ref(), Feature::Macros);
        format!(
            "{}|conn={connected}|id={:?}|name={}|steps={}|lock={locked}",
            self.device_id,
            self.open.as_ref().map(|e| e.id),
            self.name.trim(),
            self.steps.trim()
        )
    }

    pub fn sync_buttons(&mut self, connected: bool) {
        let locked = feature_locked(self.caps.as_ref(), Feature::Macros);
        let disabled = !connected || locked || self.list.is_none();
        let snap = self.snapshot_key(connected);
        self.save_btn.sync(disabled || !self.is_dirty(), self.busy, Some(&snap));
        self.delete_btn.sync(disabled || self.open.is_none(), self.busy, Some(&snap));
    }
}

#[derive(Debug, Clone)]
pub enum MacrosAction {
    Reload,
    RunCheck,
    NewMacro,
    PickMacro(u16),
    SetName(String),
    SetSteps(String),
    PasteSteps,
    ToggleRecording,
    RecordKey { down: bool, key: String },
    StopRecording,
    OpenSave,
    CancelSave,
    ConfirmSave,
    OpenDelete,
    CancelDelete,
    ConfirmDelete,
}

pub type MacrosHandler = Rc<dyn Fn(MacrosAction, &mut Window, &mut gpui::App)>;

fn fmt_kb(bytes: u32) -> String {
    let kb = f64::from(bytes) / 1024.0;
    if bytes < 10_240 { format!("{kb:.1} KB") } else { format!("{kb:.0} KB") }
}

fn modifier_token_from_keystroke_key(key: &str) -> Option<&'static str> {
    match key.trim().to_ascii_lowercase().as_str() {
        "control" | "ctrl" | "lctrl" => Some("LCTRL"),
        "shift" | "lshift" => Some("LSHIFT"),
        "alt" | "lalt" => Some("LALT"),
        "platform" | "meta" | "super" | "cmd" | "win" | "lwin" => Some("LWIN"),
        "rctrl" => Some("RCTRL"),
        "rshift" => Some("RSHIFT"),
        "ralt" => Some("RALT"),
        "rwin" => Some("RWIN"),
        _ => None,
    }
}

fn recorder_key_name(key: &str) -> Option<String> {
    modifier_token_from_keystroke_key(key).map(str::to_string).or_else(|| gpui_key_to_hid_usage(key))
}

#[allow(clippy::too_many_arguments)]
pub fn render_macros_view(
    state: &MacrosViewState,
    device_name: &str,
    kind: Kind,
    connected: bool,
    name_focus: &FocusHandle,
    steps_focus: &FocusHandle,
    record_focus: &FocusHandle,
    save_focus: &FocusHandle,
    delete_focus: &FocusHandle,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: MacrosHandler,
) -> gpui::Div {
    let is_mouse = kind == Kind::Mouse;
    let word = if is_mouse { "mouse" } else { "keyboard" };
    let short = short_name(device_name);
    let locked = feature_locked(state.caps.as_ref(), Feature::Macros);
    let disabled = !connected || locked || state.list.is_none();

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
                .child(page_title("Macros", theme))
                .child(scope_badge(PersistenceScope::Device, theme)),
        )
        .child(
            quiet_button("macros-reload", "Reload from device", !connected || state.loading, theme)
                .h(px(30.0))
                .px(px(12.0))
                .on_click(move |_, w, cx| a_reload(MacrosAction::Reload, w, cx)),
        );

    let mut content = div().flex().flex_col().gap(px(14.0)).child(header);
    let a_chk = on_action.clone();
    if let Some(notice) = check_notice(
        state.caps.as_ref(),
        &[Feature::Macros],
        state.checking,
        state.error.as_deref(),
        theme,
        move |w, cx| a_chk(MacrosAction::RunCheck, w, cx),
    ) {
        content = content.child(notice);
    } else if let Some(err) = &state.error {
        content = content.child(outcome_line(err.clone(), true, theme));
    }

    if !connected {
        content = content.child(outcome_line(
            format!("{short} is not connected. Reconnect it to read or edit onboard macros."),
            true,
            theme,
        ));
    }

    let mut stage = div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(12.0));
    stage = stage.child(hint_text(
        format!("Macros are saved in the {word} itself, so they keep working without uncoil."),
        theme,
    ));

    if let Some(list) = &state.list {
        let a_new = on_action.clone();
        let mut card = section_card(theme).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(section_title(format!("On this {word}"), theme))
                .child(
                    quiet_button("macros-new", "New macro", state.busy, theme)
                        .h(px(28.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_new(MacrosAction::NewMacro, w, cx)),
                ),
        );
        if list.macros.is_empty() {
            card = card.child(hint_text(
                format!(
                    "No macros yet. Make one on the right, then pick it for a {} on the {} page.",
                    if is_mouse { "button" } else { "key" },
                    if is_mouse { "Buttons" } else { "Keys" }
                ),
                theme,
            ));
        } else {
            for (idx, m) in list.macros.iter().enumerate() {
                let selected = state.open.as_ref().is_some_and(|o| o.id == m.id);
                let title = if m.name.trim().is_empty() { format!("Macro {}", m.id) } else { m.name.clone() };
                let mid = m.id;
                let a_pick = on_action.clone();
                card = card.child(
                    div()
                        .id(("macro-row", idx))
                        .role(Role::Button)
                        .aria_label(format!("{title}, Macro {mid}"))
                        .focusable()
                        .tab_stop(true)
                        .h(px(38.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(if selected { theme.select } else { theme.seam })
                        .when(selected, |s| s.border_2().border_color(theme.select))
                        .bg(theme.surface)
                        .on_click(move |_, w, cx| a_pick(MacrosAction::PickMacro(mid), w, cx))
                        .child(
                            div()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.ink)
                                .child(title),
                        )
                        .child(div().text_size(px(11.5)).text_color(theme.ink_3).child(format!("Macro {mid}"))),
                );
            }
        }
        let mut storage_text = format!(
            "{} of {} free, room for {} macros.",
            fmt_kb(list.storage.free_bytes),
            fmt_kb(list.storage.total_bytes),
            list.storage.max_macros
        );
        if list.storage.recyclable_bytes > 0 {
            storage_text.push_str(&format!(
                " {} is taken up by deleted macros, which only Razer Synapse can free.",
                fmt_kb(list.storage.recyclable_bytes)
            ));
        }
        card = card.child(hint_text(storage_text, theme));
        stage = stage.child(card);
    } else {
        stage = stage.child(section_card(theme).child(hint_text(
            if state.loading {
                format!("Reading the {word}…")
            } else {
                format!("Connect the {word} to view macros.")
            },
            theme,
        )));
    }

    // Right editor panel
    let open_title = state
        .open
        .as_ref()
        .map(|o| if o.name.trim().is_empty() { format!("Macro {}", o.id) } else { o.name.clone() })
        .unwrap_or_else(|| "New macro".into());
    let name_buf = state.name.clone();
    let steps_buf = state.steps.clone();
    let validation_err = state.step_validation_error();
    let snap = state.snapshot_key(connected);
    let a_name = on_action.clone();
    let a_steps = on_action.clone();
    let a_paste = on_action.clone();
    let a_rec_tog = on_action.clone();
    let a_rec_down = on_action.clone();
    let a_rec_up = on_action.clone();
    let a_save_open = on_action.clone();
    let a_save_can = on_action.clone();
    let a_save_ok = on_action.clone();
    let a_del_open = on_action.clone();
    let a_del_can = on_action.clone();
    let a_del_ok = on_action;

    let save_warning = if state.open.is_some() {
        format!(
            "This replaces the macro in the {word}'s own memory. {} that play it keep working. The old version's space isn't freed.",
            if is_mouse { "Buttons" } else { "Keys" }
        )
    } else {
        format!("This is saved in the {word}'s own memory. You can delete it here, but the space it used isn't freed.")
    };

    let steps_display =
        if state.steps.is_empty() { "tap LCTRL+C\nwait 200\nclick left".to_string() } else { state.steps.clone() };
    let steps_color = if state.steps.is_empty() { theme.ink_3 } else { theme.ink };
    let recording = state.recording;
    let busy = state.busy;
    let select = theme.select;

    let panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(340.0)))
        .flex_shrink_0()
        .overflow_hidden()
        .child(section_title(open_title, theme))
        .when(state.open.as_ref().is_some_and(|o| o.steps.is_none()), |s| {
            s.child(hint_text(
                "This macro has steps uncoil can't show, such as media keys. It still works. Saving here replaces those steps.",
                theme,
            ))
        })
        .child(field_label("Name", theme))
        .child(text_input_box(
            "macro-name-input",
            "Macro name",
            "Copy, mute, combo…",
            &state.name,
            name_focus,
            theme,
            move |ev: &KeyDownEvent, w, cx| {
                if disabled || busy {
                    return;
                }
                let mut next = name_buf.clone();
                if apply_text_key(&mut next, ev) {
                    let clamped: String = next.chars().take(MAX_NAME).collect();
                    cx.stop_propagation();
                    a_name(MacrosAction::SetName(clamped), w, cx);
                }
            },
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(field_label("Steps, one per line", theme))
                .child(
                    quiet_button("macro-paste", "Paste", disabled || state.busy || recording, theme)
                        .h(px(24.0))
                        .px(px(8.0))
                        .on_click(move |_, w, cx| a_paste(MacrosAction::PasteSteps, w, cx)),
                ),
        )
        .child(
            div()
                .id("macro-steps-box")
                .role(Role::TextInput)
                .aria_label("Macro steps")
                .track_focus(steps_focus)
                .tab_stop(!disabled && !recording)
                .min_h(px(140.0))
                .max_h(px(240.0))
                .overflow_y_scroll()
                .p(px(10.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(if validation_err.is_some() { theme.warn } else { theme.seam_2 })
                .bg(theme.surface)
                .text_size(px(12.5))
                .text_color(steps_color)
                .focus_visible(move |f| f.border_2().border_color(select))
                .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                    if disabled || recording {
                        return;
                    }
                    if (ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control) && ev.keystroke.key == "v" {
                        cx.stop_propagation();
                        a_steps(MacrosAction::PasteSteps, w, cx);
                        return;
                    }
                    let mut next = steps_buf.clone();
                    if ev.keystroke.key == "enter" {
                        next.push('\n');
                        cx.stop_propagation();
                        a_steps(MacrosAction::SetSteps(next), w, cx);
                        return;
                    }
                    if apply_text_key(&mut next, ev) {
                        cx.stop_propagation();
                        a_steps(MacrosAction::SetSteps(next), w, cx);
                    }
                })
                .child(steps_display),
        )
        .when_some(validation_err, |s, err| s.child(outcome_line(err, true, theme)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    quiet_button(
                        "macro-record-btn",
                        if recording { "Stop recording" } else { "Record keys" },
                        disabled || state.busy,
                        theme,
                    )
                    .when(recording, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(move |_, w, cx| a_rec_tog(MacrosAction::ToggleRecording, w, cx)),
                ),
        )
        .when(recording, |s| {
            s.child(
                div()
                    .id("macro-record-pad")
                    .role(Role::Group)
                    .aria_label("Recording macro keys")
                    .track_focus(record_focus)
                    .p(px(10.0))
                    .rounded(px(RADIUS_MD))
                    .border_2()
                    .border_color(theme.select)
                    .bg(theme.raised)
                    .text_size(px(12.0))
                    .text_color(theme.ink)
                    .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                        if let Some(k) = recorder_key_name(&ev.keystroke.key) {
                            cx.stop_propagation();
                            a_rec_down(MacrosAction::RecordKey { down: true, key: k }, w, cx);
                        }
                    })
                    .on_key_up(move |ev: &KeyUpEvent, w, cx| {
                        if let Some(k) = recorder_key_name(&ev.keystroke.key) {
                            cx.stop_propagation();
                            a_rec_up(MacrosAction::RecordKey { down: false, key: k }, w, cx);
                        }
                    })
                    .child("Press the keys now. Recording stops after 5 seconds without a key."),
            )
        })
        .child(hint_text(
            "tap LCTRL+C presses keys together. wait 200 pauses, in milliseconds. down A and up A hold a key. click left and wheel up work the mouse.",
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(write_button(
                    "macro-save-btn",
                    format!("Save to {word}"),
                    save_warning,
                    Some(state.name.trim().to_string()),
                    Some(snap.clone()),
                    disabled || !state.is_dirty(),
                    state.busy,
                    Some(save_focus),
                    &state.save_btn,
                    theme,
                    move |_, _, _, w, cx| a_save_open(MacrosAction::OpenSave, w, cx),
                    move |w, cx| a_save_can(MacrosAction::CancelSave, w, cx),
                    move |w, cx| a_save_ok(MacrosAction::ConfirmSave, w, cx),
                ))
                .when(state.open.is_some(), |s| {
                    s.child(write_button(
                        "macro-delete-btn",
                        "Delete".into(),
                        format!("This removes the macro from the {word}. You can't undo it here."),
                        state.open.as_ref().map(|o| format!("Macro {}", o.id)),
                        Some(snap),
                        disabled,
                        state.busy,
                        Some(delete_focus),
                        &state.delete_btn,
                        theme,
                        move |_, _, _, w, cx| a_del_open(MacrosAction::OpenDelete, w, cx),
                        move |w, cx| a_del_can(MacrosAction::CancelDelete, w, cx),
                        move |w, cx| a_del_ok(MacrosAction::ConfirmDelete, w, cx),
                    ))
                }),
        )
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

    #[test]
    fn macro_recorder_collapses_chords_and_interleaved_events() {
        let mut r = MacroRecorder::default();
        assert!(r.key(true, "LCTRL").is_empty());
        assert!(r.key(true, "LCTRL").is_empty(), "repeats ignored");
        assert!(r.key(true, "C").is_empty());
        assert!(r.key(false, "C").is_empty());
        assert_eq!(r.key(false, "LCTRL"), vec!["tap LCTRL+C"]);

        // Interleaved sequence (not all downs before all ups) emits down / wait / up
        assert!(r.key(true, "A").is_empty());
        assert!(r.key(true, "B").is_empty());
        assert!(r.key(false, "A").is_empty());
        assert!(r.key(true, "C").is_empty());
        assert!(r.key(false, "C").is_empty());
        assert_eq!(
            r.key(false, "B"),
            vec![
                "down A", "wait 20", "down B", "wait 20", "up A", "wait 20", "down C", "wait 20", "up C", "wait 20",
                "up B"
            ]
        );

        // stop() releases any held keys in reverse order
        assert!(r.key(true, "X").is_empty());
        assert_eq!(r.stop(), vec!["tap X"]);
        assert_eq!(to_lines("tap A, wait 50, tap B"), "tap A\nwait 50\ntap B");
    }

    #[test]
    fn macro_state_validation_and_snapshot_cancel_work() {
        let mut st = MacrosViewState::for_device("kb");
        st.list = Some(MacroList { storage: Default::default(), macros: Vec::new() });
        st.name = "Copy".into();
        st.steps = "tap LCTRL+C".into();
        assert!(st.is_dirty());
        let s1 = st.snapshot_key(true);
        assert!(st.save_btn.open(false, false, Some("Copy".into()), "Warn".into(), Some(s1)));
        st.steps = "bogus_cmd".into();
        assert!(st.step_validation_error().is_some());
        assert!(!st.is_dirty());
        st.sync_buttons(true);
        assert!(!st.save_btn.asking);
    }
}
