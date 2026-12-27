//! Device → Dial & Screen view: single-action `WriteButton` two-step flow for
//! `dial.get`/`dial.set` and `oled.get`/`oled.set` with quoted read-back outcomes.

use gpui::{FontWeight, ParentElement, Role, Styled, Window, div, prelude::*, px};
use std::rc::Rc;
use uncoil_core::features::Feature;
use uncoil_core::features::dial::{DialMode, DialState};
use uncoil_core::features::oled::OledState;
use uncoil_core::features::profile::ProfileInfo;
use uncoil_core::ipc::Capabilities;

use crate::art::catalog::dial_mode_label;
use crate::battery::short_name;
use crate::components::check_notice::{check_notice, feature_locked};
use crate::components::primitives::{
    PersistenceScope, field_label, hint_text, outcome_line, page_title, quiet_button, scope_badge, section_card,
    section_title, slider_row,
};
use crate::components::write_button::{WriteButtonState, write_button};
use crate::theme::{RADIUS_MD, SwatchTheme};

#[derive(Debug, Clone)]
pub struct DialScreenViewState {
    pub device_id: String,
    pub caps: Option<Capabilities>,
    pub profiles: Option<ProfileInfo>,
    pub selected_profile: Option<u8>,
    pub profile_needed: bool,
    pub dial: Option<DialState>,
    pub dial_choice: Option<DialMode>,
    pub oled: Option<OledState>,
    pub oled_brightness: u8,
    pub dial_btn: WriteButtonState,
    pub oled_btn: WriteButtonState,
    pub dial_outcome: Option<(String, bool)>,
    pub oled_outcome: Option<(String, bool)>,
    pub busy: bool,
    pub checking: bool,
    pub error: Option<String>,
}

impl DialScreenViewState {
    pub fn for_device(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            caps: None,
            profiles: None,
            selected_profile: None,
            profile_needed: false,
            dial: None,
            dial_choice: None,
            oled: None,
            oled_brightness: 100,
            dial_btn: WriteButtonState::default(),
            oled_btn: WriteButtonState::default(),
            dial_outcome: None,
            oled_outcome: None,
            busy: false,
            checking: false,
            error: None,
        }
    }

    pub fn dial_snapshot(&self, connected: bool) -> String {
        format!(
            "{}|conn={connected}|prof={:?}|mode={:?}|lock={}",
            self.device_id,
            self.selected_profile,
            self.dial_choice,
            feature_locked(self.caps.as_ref(), Feature::Dial)
        )
    }

    pub fn oled_snapshot(&self, connected: bool) -> String {
        format!(
            "{}|conn={connected}|bright={}|lock={}",
            self.device_id,
            self.oled_brightness,
            feature_locked(self.caps.as_ref(), Feature::Oled)
        )
    }

    pub fn sync_buttons(&mut self, connected: bool) {
        let dial_dis = !connected
            || feature_locked(self.caps.as_ref(), Feature::Dial)
            || self.selected_profile.is_none()
            || self.dial_choice.is_none();
        let oled_dis = !connected || feature_locked(self.caps.as_ref(), Feature::Oled);
        let ds = self.dial_snapshot(connected);
        let os = self.oled_snapshot(connected);
        self.dial_btn.sync(dial_dis, self.busy, Some(&ds));
        self.oled_btn.sync(oled_dis, self.busy, Some(&os));
    }
}

#[derive(Debug, Clone)]
pub enum DialScreenAction {
    SelectProfile(u8),
    SelectDialMode(DialMode),
    SetOledBrightness(u8),
    OpenDialConfirm(Option<String>, String, Option<String>),
    CancelDialConfirm,
    ConfirmDialSave,
    OpenOledConfirm(Option<String>, String, Option<String>),
    CancelOledConfirm,
    ConfirmOledSave,
    RunCheck,
    Reload,
}

pub type DialScreenHandler = Rc<dyn Fn(DialScreenAction, &mut Window, &mut gpui::App)>;

pub fn render_dial_screen_view(
    state: &DialScreenViewState,
    device_name: &str,
    connected: bool,
    dial_focus: &gpui::FocusHandle,
    oled_focus: &gpui::FocusHandle,
    theme: &SwatchTheme,
    on_action: DialScreenHandler,
) -> gpui::Div {
    let short = short_name(device_name);
    let has_dial = state.caps.as_ref().is_some_and(|c| c.features.contains(&Feature::Dial));
    let has_oled = state.caps.as_ref().is_some_and(|c| c.features.contains(&Feature::Oled));
    let dial_locked = feature_locked(state.caps.as_ref(), Feature::Dial);
    let oled_locked = feature_locked(state.caps.as_ref(), Feature::Oled);

    let a_reload = on_action.clone();
    let mut root = div().flex().flex_col().gap(px(16.0)).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(page_title("Dial & Screen", theme))
                    .child(scope_badge(PersistenceScope::Device, theme)),
            )
            .child(
                quiet_button("ds-reload", "Reload from device", !connected || state.busy, theme)
                    .h(px(30.0))
                    .px(px(12.0))
                    .on_click(move |_, w, cx| a_reload(DialScreenAction::Reload, w, cx)),
            ),
    );

    let gated: Vec<Feature> = [Feature::Dial, Feature::Oled]
        .into_iter()
        .filter(|&f| state.caps.as_ref().is_some_and(|c| c.features.contains(&f)))
        .collect();
    let a_chk = on_action.clone();
    if let Some(notice) =
        check_notice(state.caps.as_ref(), &gated, state.checking, state.error.as_deref(), theme, move |w, cx| {
            a_chk(DialScreenAction::RunCheck, w, cx)
        })
    {
        root = root.child(notice);
    } else if let Some(err) = &state.error {
        root = root.child(outcome_line(err.clone(), true, theme));
    }

    if has_dial {
        let mut card = section_card(theme).child(section_title("Command dial", theme));
        if let Some(pinfo) = &state.profiles
            && pinfo.ids.len() > 1
        {
            let mut row = div().flex().items_center().gap(px(6.0)).child(field_label("Onboard profile", theme));
            for &pid in &pinfo.ids {
                let ap = on_action.clone();
                let active = state.selected_profile == Some(pid);
                row = row.child(
                    quiet_button(("ds-prof", pid as usize), pid.to_string(), state.busy, theme)
                        .h(px(28.0))
                        .px(px(10.0))
                        .when(active, |s| s.border_color(theme.select).bg(theme.surface_2))
                        .on_click(move |_, w, cx| ap(DialScreenAction::SelectProfile(pid), w, cx)),
                );
            }
            card = card.child(row);
        }

        if state.profile_needed {
            card = card.child(hint_text("Pick an onboard profile above before changing the dial mode.", theme));
        } else {
            let modes = state
                .caps
                .as_ref()
                .map(|c| c.dial_modes.as_slice())
                .filter(|m| !m.is_empty())
                .unwrap_or(&DialMode::ALL);
            let current_mode = state.dial.as_ref().and_then(|d| d.mode);
            let mut list =
                div().id("dial-modes").role(Role::RadioGroup).aria_label("Dial mode").flex().flex_col().gap(px(4.0));
            for (idx, &mode) in modes.iter().enumerate() {
                let chosen = state.dial_choice == Some(mode);
                let on_dev = current_mode == Some(mode);
                let am = on_action.clone();
                list = list.child(
                    div()
                        .id(("dial-mode", idx))
                        .role(Role::RadioButton)
                        .aria_label(dial_mode_label(mode))
                        .focusable()
                        .tab_stop(chosen)
                        .h(px(34.0))
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(if chosen { theme.select } else { theme.seam })
                        .bg(if chosen { theme.surface_2 } else { theme.surface })
                        .on_click(move |_, w, cx| am(DialScreenAction::SelectDialMode(mode), w, cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .h(px(14.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(if chosen { theme.select } else { theme.seam_2 })
                                        .when(chosen, |s| s.bg(theme.select)),
                                )
                                .child(div().text_size(px(13.0)).text_color(theme.ink).child(dial_mode_label(mode))),
                        )
                        .when(on_dev, |s| {
                            s.child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.ink_3)
                                    .child("On device"),
                            )
                        }),
                );
            }
            card = card.child(list);

            let dial_dirty = state.dial_choice.is_some() && state.dial_choice != current_mode;
            let dial_dis = !connected || dial_locked || !dial_dirty || state.selected_profile.is_none();
            let dial_summary = state.dial_choice.map(|m| {
                format!(
                    "Profile {} · {} → {}",
                    state.selected_profile.unwrap_or(1),
                    current_mode.map(dial_mode_label).unwrap_or("Unknown"),
                    dial_mode_label(m)
                )
            });
            let ao = on_action.clone();
            let ac = on_action.clone();
            let ak = on_action.clone();
            card = card.child(write_button(
                "dial-write",
                format!("Save dial mode to {short}"),
                format!(
                    "This writes the dial mode into {short}'s onboard memory. You can switch it back here at any time."
                ),
                dial_summary,
                Some(state.dial_snapshot(connected)),
                dial_dis,
                state.busy,
                Some(dial_focus),
                &state.dial_btn,
                theme,
                move |sum, warn, snap, w, cx| ao(DialScreenAction::OpenDialConfirm(sum, warn, snap), w, cx),
                move |w, cx| ac(DialScreenAction::CancelDialConfirm, w, cx),
                move |w, cx| ak(DialScreenAction::ConfirmDialSave, w, cx),
            ));
            if let Some((txt, bad)) = &state.dial_outcome {
                card = card.child(outcome_line(txt.clone(), *bad, theme));
            }
        }
        root = root.child(card);
    }

    if has_oled {
        let on_dev = state.oled.as_ref().and_then(|o| o.brightness);
        let oled_dirty = on_dev.is_some_and(|b| b != state.oled_brightness);
        let ab = on_action.clone();
        let ao = on_action.clone();
        let ac = on_action.clone();
        let ak = on_action;
        let mut card = section_card(theme).child(section_title("Screen", theme)).child(slider_row(
            "oled-brightness",
            "OLED brightness",
            format!("{}%", state.oled_brightness),
            0.0,
            100.0,
            5.0,
            f32::from(state.oled_brightness),
            Some(("0%", "100%")),
            !connected || state.busy,
            theme,
            move |v, w, cx| ab(DialScreenAction::SetOledBrightness(v.round() as u8), w, cx),
        ));
        if let Some(o) = &state.oled {
            let dim = o.time_to_dim_minutes.map(|m| format!("{m} min")).unwrap_or_else(|| "—".into());
            let home = o.home_screen.as_deref().unwrap_or("—");
            card = card.child(hint_text(format!("Home screen: {home} · Dims after: {dim} (read-only)"), theme));
        }
        card = card.child(write_button(
            "oled-write",
            format!("Save brightness to {short}"),
            format!("This saves the OLED brightness in {short}'s onboard memory."),
            on_dev.map(|b| format!("OLED brightness: {b}% → {}%", state.oled_brightness)),
            Some(state.oled_snapshot(connected)),
            !connected || oled_locked || !oled_dirty,
            state.busy,
            Some(oled_focus),
            &state.oled_btn,
            theme,
            move |sum, warn, snap, w, cx| ao(DialScreenAction::OpenOledConfirm(sum, warn, snap), w, cx),
            move |w, cx| ac(DialScreenAction::CancelOledConfirm, w, cx),
            move |w, cx| ak(DialScreenAction::ConfirmOledSave, w, cx),
        ));
        if let Some((txt, bad)) = &state.oled_outcome {
            card = card.child(outcome_line(txt.clone(), *bad, theme));
        }
        root = root.child(card);
    }

    if !has_dial && !has_oled {
        root = root.child(
            section_card(theme).child(hint_text("This device does not report a command dial or OLED screen.", theme)),
        );
    }

    root
}
