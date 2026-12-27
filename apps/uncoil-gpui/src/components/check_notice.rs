//! Read-only safety check banner for experimental devices and unverified features.
//! Ported from `apps/uncoil/src/lib/components/CheckNotice.svelte`.

use gpui::{FontWeight, ParentElement, Role, Styled, div, prelude::*, px};
use uncoil_core::features::Feature;
use uncoil_core::ipc::{Capabilities, CheckState, FeatureCheck};

use crate::art::catalog::{check_reads, join_words};
use crate::components::primitives::{outcome_line, quiet_button};
use crate::theme::{RADIUS_LG, SwatchTheme};

pub fn check_of(caps: Option<&Capabilities>, feature: Feature) -> Option<&FeatureCheck> {
    caps?.checks.iter().find(|c| c.feature == feature)
}

pub fn feature_locked(caps: Option<&Capabilities>, feature: Feature) -> bool {
    matches!(check_of(caps, feature).map(|c| c.state), Some(CheckState::Untested | CheckState::Failed))
}

pub fn check_notice(
    caps: Option<&Capabilities>,
    features: &[Feature],
    busy: bool,
    error: Option<&str>,
    theme: &SwatchTheme,
    on_run: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Option<gpui::Stateful<gpui::Div>> {
    let caps = caps?;
    let pending: Vec<&FeatureCheck> = features
        .iter()
        .filter_map(|&f| check_of(Some(caps), f))
        .filter(|c| matches!(c.state, CheckState::Untested | CheckState::Failed))
        .collect();
    if pending.is_empty() {
        return None;
    }

    let failed: Vec<&FeatureCheck> = pending.iter().copied().filter(|c| c.state == CheckState::Failed).collect();
    let word = match caps.kind {
        uncoil_core::device::Kind::Keyboard => "keyboard",
        uncoil_core::device::Kind::Mouse => "mouse",
        _ => "device",
    };
    let reads_vec: Vec<&str> = {
        let mut v = Vec::new();
        for c in &pending {
            let r = check_reads(c.feature, caps.kind);
            if !v.contains(&r) {
                v.push(r);
            }
        }
        v
    };
    let reads = join_words(&reads_vec);
    let why = if caps.support == uncoil_core::device::Support::Experimental {
        format!("This {word} is experimental.")
    } else {
        format!("Nobody has confirmed these settings on this {word} yet.")
    };
    let lit = caps.features.contains(&Feature::Lighting);

    let mut body = div().flex().flex_col().gap(px(6.0));
    if !failed.is_empty() {
        body = body
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink)
                    .child("Changes are switched off"),
            )
            .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(format!(
                "uncoil couldn't confirm this {word} answers the way it expects, so it won't change settings stored on it.{}",
                if lit { " Lighting still works." } else { "" }
            )));
        for c in &failed {
            if let Some(detail) = &c.detail {
                body = body.child(outcome_line(detail.clone(), true, theme));
            }
        }
    } else {
        body = body
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink)
                    .child("Check before changing settings"),
            )
            .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(format!(
                "{why} Before uncoil changes anything stored on it, it reads {reads} to make sure the {word} answers the way it expects. Nothing is written."
            )));
    }
    if let Some(err) = error {
        body = body.child(outcome_line(err.to_string(), true, theme));
    }
    let btn_label = if busy {
        "Checking…"
    } else if !failed.is_empty() {
        "Run check again"
    } else {
        "Run check"
    };
    body = body.child(
        div()
            .pt(px(4.0))
            .child(quiet_button("check-run-btn", btn_label, busy, theme).on_click(move |_, w, cx| on_run(w, cx))),
    );

    Some(
        div()
            .id("check-notice")
            .role(Role::Region)
            .aria_label("Check before changing settings")
            .p(px(14.0))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(theme.seam_2)
            .bg(theme.surface)
            .child(body),
    )
}
