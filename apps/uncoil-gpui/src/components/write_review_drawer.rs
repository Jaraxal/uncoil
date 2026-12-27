//! Sticky single-device onboard write review drawer (`WriteReviewDrawer`).
//! Freezes device, profile, layer, staged items, warning, and `snapshot_key` on open;
//! auto-cancels confirmation immediately on disconnect, profile/layer change, mutation, or busy/disabled.

use gpui::{FontWeight, KeyDownEvent, ParentElement, Role, Styled, div, prelude::*, px};

use crate::components::primitives::{primary_button, quiet_button};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, SwatchTheme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedWriteKind {
    Set,
    Reset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedWriteItem {
    pub id: String,
    pub label: String,
    pub before: String,
    pub after: String,
    pub kind: StagedWriteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedWriteStatus {
    Verified,
    Unchanged,
    Mismatch,
    Failed,
    Skipped,
}

impl StagedWriteStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "Verified",
            Self::Unchanged => "Unchanged",
            Self::Mismatch => "Mismatch",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedWriteOutcome {
    pub id: String,
    pub label: String,
    pub status: StagedWriteStatus,
    pub detail: String,
}

pub fn results_summary(device_name: &str, results: &[StagedWriteOutcome]) -> String {
    let mut verified = 0usize;
    let mut unchanged = 0usize;
    let mut mismatch = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    for r in results {
        match r.status {
            StagedWriteStatus::Verified => verified += 1,
            StagedWriteStatus::Unchanged => unchanged += 1,
            StagedWriteStatus::Mismatch => mismatch += 1,
            StagedWriteStatus::Failed => failed += 1,
            StagedWriteStatus::Skipped => skipped += 1,
        }
    }
    let mut parts = Vec::new();
    if verified > 0 {
        parts.push(format!("{verified} verified"));
    }
    if unchanged > 0 {
        parts.push(format!("{unchanged} unchanged"));
    }
    if mismatch > 0 {
        parts.push(format!("{mismatch} mismatch"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    let has_problem = mismatch > 0 || failed > 0 || skipped > 0;
    let has_success = verified > 0 || unchanged > 0;
    if has_problem && has_success {
        format!("Saved partially — {}", parts.join(", "))
    } else if has_problem {
        if mismatch > 0 && failed == 0 && skipped == 0 {
            format!("Write did not verify — {}", parts.join(", "))
        } else {
            format!("Could not save all changes — {}", parts.join(", "))
        }
    } else if verified == 0 && unchanged > 0 {
        format!("Nothing written — {}", parts.join(", "))
    } else {
        format!("Saved to {device_name} — {}", parts.join(", "))
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WriteReviewDrawerState {
    pub reviewing: bool,
    pub frozen_device_name: String,
    pub frozen_profile: Option<u8>,
    pub frozen_layer: String,
    pub frozen_items: Vec<StagedWriteItem>,
    pub frozen_warning: String,
    pub frozen_snapshot: String,
}

impl WriteReviewDrawerState {
    #[allow(clippy::too_many_arguments)]
    pub fn open_review(
        &mut self,
        device_name: &str,
        profile: Option<u8>,
        layer: &str,
        items: &[StagedWriteItem],
        warning: &str,
        snapshot_key: &str,
        disabled: bool,
        busy: bool,
    ) -> bool {
        if disabled || busy || items.is_empty() {
            return false;
        }
        self.frozen_device_name = device_name.to_string();
        self.frozen_profile = profile;
        self.frozen_layer = layer.to_string();
        self.frozen_items = items.to_vec();
        self.frozen_warning = warning.to_string();
        self.frozen_snapshot = snapshot_key.to_string();
        self.reviewing = true;
        true
    }

    /// Auto-cancels open review immediately on disconnect, profile/layer switch, edit mutation,
    /// empty batch, disabled, or busy state.
    pub fn sync(&mut self, disabled: bool, busy: bool, items_empty: bool, snapshot_key: &str) -> bool {
        if !self.reviewing {
            return false;
        }
        if disabled || busy || items_empty || self.frozen_snapshot != snapshot_key {
            self.reviewing = false;
            return true;
        }
        false
    }

    pub fn cancel(&mut self) -> bool {
        if !self.reviewing {
            return false;
        }
        self.reviewing = false;
        true
    }

    /// Returns frozen items only if review was open and live snapshot matches the frozen snapshot.
    pub fn confirm(
        &mut self,
        disabled: bool,
        busy: bool,
        items_empty: bool,
        snapshot_key: &str,
    ) -> Option<Vec<StagedWriteItem>> {
        if !self.reviewing {
            return None;
        }
        if disabled || busy || items_empty || self.frozen_snapshot != snapshot_key {
            self.reviewing = false;
            return None;
        }
        self.reviewing = false;
        Some(self.frozen_items.clone())
    }

    pub fn should_ignore_confirm_key(ev: &KeyDownEvent) -> bool {
        ev.is_held && matches!(ev.keystroke.key.as_str(), "enter" | "space")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn write_review_drawer(
    device_name: &str,
    items: &[StagedWriteItem],
    results: Option<&[StagedWriteOutcome]>,
    disabled: bool,
    busy: bool,
    trigger_focus: Option<&gpui::FocusHandle>,
    state: &WriteReviewDrawerState,
    theme: &SwatchTheme,
    on_remove: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
    on_discard: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_open_review: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_cancel: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_confirm: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    on_dismiss_results: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Option<gpui::Stateful<gpui::Div>> {
    let has_results = results.is_some_and(|r| !r.is_empty());
    if items.is_empty() && !has_results {
        return None;
    }

    let mut drawer = div()
        .id("write-review-drawer")
        .role(Role::Region)
        .aria_label(format!("Onboard changes for {device_name}"))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .p(px(14.0))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme.seam_2)
        .bg(theme.surface);

    // Read-back results block
    if let Some(res) = results
        && !res.is_empty()
    {
        let has_problem = res.iter().any(|r| {
            matches!(r.status, StagedWriteStatus::Mismatch | StagedWriteStatus::Failed | StagedWriteStatus::Skipped)
        });
        let summary = results_summary(device_name, res);
        let mut res_box = div()
            .id("write-results")
            .role(Role::Status)
            .aria_label(summary.clone())
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(if has_problem { theme.warn } else { theme.seam })
            .bg(theme.raised)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink)
                            .child(summary),
                    )
                    .child(
                        quiet_button("drawer-dismiss-results", "Dismiss", false, theme)
                            .h(px(26.0))
                            .px(px(10.0))
                            .on_click(move |_, w, cx| on_dismiss_results(w, cx)),
                    ),
            );

        for (idx, r) in res.iter().enumerate() {
            let (dot_col, badge_border, badge_text) = match r.status {
                StagedWriteStatus::Verified => (theme.ok, theme.seam, theme.ink_2),
                StagedWriteStatus::Unchanged => (theme.ink_3, theme.seam, theme.ink_2),
                StagedWriteStatus::Mismatch | StagedWriteStatus::Failed => (theme.warn, theme.warn, theme.warn),
                StagedWriteStatus::Skipped => (theme.ink_4, theme.seam, theme.ink_3),
            };
            res_box = res_box.child(
                div()
                    .id(("write-result-row", idx))
                    .flex()
                    .items_baseline()
                    .gap(px(10.0))
                    .text_size(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(7.0))
                            .py(px(1.5))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(badge_border)
                            .bg(theme.surface)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(badge_text)
                            .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(dot_col))
                            .child(r.status.label()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(theme.ink).child(r.label.clone()))
                            .child(div().text_color(theme.ink_2).child(r.detail.clone())),
                    ),
            );
        }
        drawer = drawer.child(res_box);
    }

    if !items.is_empty() {
        if !state.reviewing {
            let count = items.len();
            let noun = if count == 1 { "change" } else { "changes" };
            let review_label =
                if busy { format!("Saving to {device_name}…") } else { format!("Review & save to {device_name}") };
            drawer = drawer.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(theme.changed))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.ink)
                                    .child(format!("{count} unsaved {noun} for {device_name}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                quiet_button("drawer-discard", "Discard all", busy, theme)
                                    .on_click(move |_, w, cx| on_discard(w, cx)),
                            )
                            .child({
                                let mut btn = primary_button(
                                    "drawer-review",
                                    review_label,
                                    disabled || busy || items.is_empty(),
                                    theme,
                                )
                                .on_click(move |_, w, cx| on_open_review(w, cx));
                                if let Some(fh) = trigger_focus {
                                    btn = btn.track_focus(fh);
                                }
                                btn
                            }),
                    ),
            );

            let cb_remove = std::rc::Rc::new(on_remove);
            let mut list = div()
                .id("staged-items-list")
                .role(Role::List)
                .aria_label("Staged changes")
                .flex()
                .flex_col()
                .gap(px(4.0))
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.seam);
            for (idx, item) in items.iter().enumerate() {
                let item_id = item.id.clone();
                let cb_r = cb_remove.clone();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(12.5))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.ink)
                                        .child(item.label.clone()),
                                )
                                .when(item.kind == StagedWriteKind::Reset, |s| {
                                    s.child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(theme.seam)
                                            .bg(theme.raised)
                                            .text_size(px(11.0))
                                            .text_color(theme.ink_3)
                                            .child("Restore"),
                                    )
                                })
                                .child(div().text_color(theme.ink_4).child("·"))
                                .child(
                                    div().text_color(theme.ink_2).child(format!("{} → {}", item.before, item.after)),
                                ),
                        )
                        .child(
                            quiet_button(("drawer-remove", idx), "Remove", busy, theme)
                                .h(px(24.0))
                                .px(px(8.0))
                                .aria_label(format!("Remove {}", item.label))
                                .on_click(move |_, w, cx| cb_r(item_id.clone(), w, cx)),
                        ),
                );
            }
            drawer = drawer.child(list);
        } else {
            let on_cancel = std::rc::Rc::new(on_cancel);
            let on_cancel_esc = on_cancel.clone();
            let restore_esc = trigger_focus.cloned();
            let restore_btn = trigger_focus.cloned();
            let on_confirm = std::rc::Rc::new(on_confirm);
            let on_confirm_key = on_confirm.clone();
            let count = state.frozen_items.len();
            let noun = if count == 1 { "change" } else { "changes" };

            let mut confirm_box = div()
                .id("drawer-confirm-group")
                .role(Role::Group)
                .aria_label("Confirm onboard save")
                .flex()
                .flex_col()
                .gap(px(10.0))
                .p(px(14.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(theme.seam_2)
                .bg(theme.surface_2)
                .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        on_cancel_esc(w, cx);
                        if let Some(fh) = &restore_esc {
                            w.focus(fh, cx);
                        }
                    }
                })
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.ink)
                        .child(format!("Save {count} {noun} to {}?", state.frozen_device_name)),
                );

            for item in &state.frozen_items {
                confirm_box = confirm_box.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.5))
                        .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(item.label.clone()))
                        .child(div().text_color(theme.ink_4).child("·"))
                        .child(div().text_color(theme.ink_2).child(format!("{} → {}", item.before, item.after))),
                );
            }

            confirm_box = confirm_box
                .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(state.frozen_warning.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            primary_button("drawer-confirm-save", "Confirm save", false, theme)
                                .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                                    if WriteReviewDrawerState::should_ignore_confirm_key(ev) {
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
                        .child(quiet_button("drawer-cancel", "Cancel", false, theme).on_click(move |_, w, cx| {
                            on_cancel(w, cx);
                            if let Some(fh) = &restore_btn {
                                w.focus(fh, cx);
                            }
                        })),
                );
            drawer = drawer.child(confirm_box);
        }
    }

    Some(drawer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: &str) -> StagedWriteItem {
        StagedWriteItem {
            id: id.into(),
            label: "P (Fn)".into(),
            before: "P".into(),
            after: "Print Screen".into(),
            kind: StagedWriteKind::Set,
        }
    }

    #[test]
    fn review_drawer_freezes_items_and_auto_cancels_on_snapshot_mismatch() {
        let mut st = WriteReviewDrawerState::default();
        let items = vec![sample_item("p")];
        assert!(st.open_review(
            "BlackWidow V4 Pro 75%",
            Some(1),
            "hypershift",
            &items,
            "Persists on device.",
            "snap-1",
            false,
            false
        ));
        assert!(st.reviewing);
        assert_eq!(st.frozen_items.len(), 1);
        // Same snapshot stays open.
        assert!(!st.sync(false, false, false, "snap-1"));
        // Profile/layer/edit/disconnect change mutates snapshot -> auto-cancel!
        assert!(st.sync(false, false, false, "snap-2"));
        assert!(!st.reviewing);
        assert!(st.confirm(false, false, false, "snap-2").is_none());

        // Valid confirm returns frozen items, ignoring any later mismatch check.
        assert!(st.open_review("BlackWidow V4 Pro 75%", Some(1), "hypershift", &items, "Warn", "snap-2", false, false));
        let confirmed = st.confirm(false, false, false, "snap-2").unwrap();
        assert_eq!(confirmed, items);
        assert!(!st.reviewing);
    }

    #[test]
    fn summary_words_report_all_outcome_states() {
        let all_ok = vec![StagedWriteOutcome {
            id: "1".into(),
            label: "P".into(),
            status: StagedWriteStatus::Verified,
            detail: "Read back Print Screen".into(),
        }];
        assert_eq!(results_summary("Keyboard", &all_ok), "Saved to Keyboard — 1 verified");

        let partial = vec![
            StagedWriteOutcome {
                id: "1".into(),
                label: "P".into(),
                status: StagedWriteStatus::Verified,
                detail: "ok".into(),
            },
            StagedWriteOutcome {
                id: "2".into(),
                label: "A".into(),
                status: StagedWriteStatus::Failed,
                detail: "guard".into(),
            },
        ];
        assert_eq!(results_summary("Keyboard", &partial), "Saved partially — 1 verified, 1 failed");
    }
}
