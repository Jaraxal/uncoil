//! Two-step single-action onboard write button (`WriteButton`) enforcing frozen snapshots,
//! auto-cancel on state mutation / disconnect, `Escape` cancellation, and key-repeat suppression.

use gpui::{FontWeight, KeyDownEvent, ParentElement, Role, Styled, div, prelude::*, px};

use crate::components::primitives::{primary_button, quiet_button};
use crate::theme::{RADIUS_LG, SwatchTheme};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WriteButtonState {
    pub asking: bool,
    pub frozen_summary: Option<String>,
    pub frozen_warning: String,
    pub frozen_snapshot: Option<String>,
}

impl WriteButtonState {
    /// Synchronize with live props; auto-cancels immediately if disabled, busy, or snapshot changed.
    pub fn sync(&mut self, disabled: bool, busy: bool, snapshot_key: Option<&str>) -> bool {
        if !self.asking {
            return false;
        }
        let snapshot_changed = self.frozen_snapshot.as_deref() != snapshot_key;
        if disabled || busy || snapshot_changed {
            self.asking = false;
            return true;
        }
        false
    }

    pub fn open(
        &mut self,
        disabled: bool,
        busy: bool,
        summary: Option<String>,
        warning: String,
        snapshot_key: Option<String>,
    ) -> bool {
        if disabled || busy {
            return false;
        }
        self.frozen_summary = summary;
        self.frozen_warning = warning;
        self.frozen_snapshot = snapshot_key;
        self.asking = true;
        true
    }

    pub fn cancel(&mut self) -> bool {
        if !self.asking {
            return false;
        }
        self.asking = false;
        true
    }

    /// Attempt to confirm. Returns `true` only if confirmation was open, state is valid,
    /// and `snapshot_key` matches the frozen snapshot.
    pub fn confirm(&mut self, disabled: bool, busy: bool, snapshot_key: Option<&str>) -> bool {
        if !self.asking {
            return false;
        }
        if disabled || busy || self.frozen_snapshot.as_deref() != snapshot_key {
            self.asking = false;
            return false;
        }
        self.asking = false;
        true
    }

    /// Returns `true` if a key-down event should be treated as an ignored auto-repeat on Confirm.
    pub fn should_ignore_confirm_key(ev: &KeyDownEvent) -> bool {
        ev.is_held && matches!(ev.keystroke.key.as_str(), "enter" | "space")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn write_button(
    id_prefix: &'static str,
    label: String,
    warning: String,
    summary: Option<String>,
    snapshot_key: Option<String>,
    disabled: bool,
    busy: bool,
    trigger_focus: Option<&gpui::FocusHandle>,
    state: &WriteButtonState,
    theme: &SwatchTheme,
    on_open: impl Fn(Option<String>, String, Option<String>, &mut gpui::Window, &mut gpui::App) + 'static,
    on_cancel: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_confirm: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    if !state.asking {
        let btn_label = if busy { "Saving…".to_string() } else { label };
        let mut btn =
            primary_button((id_prefix, 0usize), btn_label, disabled || busy, theme).on_click(move |_, w, cx| {
                on_open(summary.clone(), warning.clone(), snapshot_key.clone(), w, cx);
            });
        if let Some(fh) = trigger_focus {
            btn = btn.track_focus(fh);
        }
        return div().id((id_prefix, 100usize)).child(btn);
    }

    let on_cancel = std::rc::Rc::new(on_cancel);
    let on_cancel_esc = on_cancel.clone();
    let restore_esc = trigger_focus.cloned();
    let restore_btn = trigger_focus.cloned();
    let on_confirm = std::rc::Rc::new(on_confirm);
    let on_confirm_key = on_confirm.clone();

    div()
        .id((id_prefix, 1usize))
        .role(Role::Group)
        .aria_label("Confirm")
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(RADIUS_LG))
        .bg(theme.surface_2)
        .border_1()
        .border_color(theme.seam_2)
        .on_key_down(move |ev: &KeyDownEvent, w, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                on_cancel_esc(w, cx);
                if let Some(fh) = &restore_esc {
                    w.focus(fh, cx);
                }
            }
        })
        .when_some(state.frozen_summary.clone(), |s, sum| {
            s.child(div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.ink).child(sum))
        })
        .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(state.frozen_warning.clone()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    primary_button((id_prefix, 2usize), "Confirm", false, theme)
                        .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                            if WriteButtonState::should_ignore_confirm_key(ev) {
                                cx.stop_propagation();
                                return;
                            }
                            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                on_confirm_key(w, cx);
                            }
                        })
                        .on_click(move |_, w, cx| on_confirm(w, cx)),
                )
                .child(quiet_button((id_prefix, 3usize), "Cancel", false, theme).on_click(move |_, w, cx| {
                    on_cancel(w, cx);
                    if let Some(fh) = &restore_btn {
                        w.focus(fh, cx);
                    }
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_button_freezes_and_auto_cancels_on_state_change() {
        let mut s = WriteButtonState::default();
        assert!(s.open(false, false, Some("Profile 1 · Esc".into()), "Saves on device.".into(), Some("k1".into())));
        assert!(s.asking);
        // Same snapshot stays open.
        assert!(!s.sync(false, false, Some("k1")));
        assert!(s.asking);
        // Snapshot change auto-cancels.
        assert!(s.sync(false, false, Some("k2")));
        assert!(!s.asking);
        assert!(!s.confirm(false, false, Some("k2")));

        // Disabled or busy auto-cancels.
        assert!(s.open(false, false, None, "Warn".into(), Some("k1".into())));
        assert!(s.sync(true, false, Some("k1")));
        assert!(!s.asking);
    }
}
