//! Device → Device Info view: plain-words overview, experimental checks runner,
//! and collapsed-by-default **Technical details** disclosure (Plain Words Rule).

use gpui::{FontWeight, ParentElement, Styled, Window, div, prelude::*, px};
use std::rc::Rc;
use uncoil_core::config::DeviceStatus;
use uncoil_core::device::{Kind, Support};
use uncoil_core::features::info::DeviceDetails;
use uncoil_core::features::profile::ProfileInfo;
use uncoil_core::ipc::{Capabilities, CheckState, DeviceInfo};

use crate::art::catalog::{check_reads, feature_name, state_name};
use crate::battery::short_name;
use crate::components::primitives::{
    disclosure, hint_text, outcome_line, page_title, quiet_button, section_card, section_title, status_dot,
};
use crate::theme::{RADIUS_MD, SwatchTheme};

#[derive(Debug, Clone, Default)]
pub struct DeviceInfoViewState {
    pub device_id: String,
    pub info: Option<DeviceInfo>,
    pub caps: Option<Capabilities>,
    pub details: Option<DeviceDetails>,
    pub profiles: Option<ProfileInfo>,
    pub tech_open: bool,
    pub checking: bool,
    pub error: Option<String>,
    pub copied: bool,
}

impl DeviceInfoViewState {
    pub fn for_device(device_id: impl Into<String>) -> Self {
        Self { device_id: device_id.into(), ..Self::default() }
    }

    pub fn diagnostics_text(
        &self,
        status: Option<&DeviceStatus>,
        engine_version: Option<&str>,
        leds: Option<usize>,
    ) -> String {
        let pid = status
            .map(|s| s.product_id)
            .or_else(|| self.info.as_ref().map(|i| i.product_id))
            .map(|p| format!("0x{p:04X}"))
            .unwrap_or_else(|| "unknown".into());
        let fw = self.details.as_ref().and_then(|d| d.firmware.as_deref()).unwrap_or("unknown");
        let link = status.map(|s| s.connection.as_str()).unwrap_or("none");
        let mut lines = vec![
            format!("App version: {}", uncoil_core::build_info::full_version()),
            format!("Engine version: {}", engine_version.unwrap_or("not running")),
            format!("Device ID: {}", self.device_id),
            format!("Support: {}", self.info.as_ref().map(|i| i.support.as_str()).unwrap_or("unknown")),
            format!("Link: {link}"),
            format!("USB product ID: {pid}"),
            format!("Firmware: {fw}"),
            format!("LEDs: {}", leds.map(|n| n.to_string()).unwrap_or_else(|| "—".into())),
            format!("Busy retries: {}", status.map(|s| s.busy_retries.to_string()).unwrap_or_else(|| "—".into())),
            format!("Errors: {}", status.map(|s| s.errors.to_string()).unwrap_or_else(|| "—".into())),
        ];
        if let Some(d) = &self.details {
            if let Some(code) = d.layout_code {
                lines.push(format!("Layout: {} (code {code})", d.layout.as_deref().unwrap_or("unknown")));
            }
            if let Some(v) = &d.variant {
                lines.push(format!("Colour: {v}"));
            }
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone)]
pub enum DeviceInfoAction {
    ToggleTech(bool),
    RunChecks,
    CopyDiagnostics(String),
}

fn kv_row(k: &'static str, v: String, theme: &SwatchTheme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .text_size(px(13.0))
        .child(div().text_color(theme.ink_3).child(k))
        .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(v))
}

pub type DeviceInfoHandler = Rc<dyn Fn(DeviceInfoAction, &mut Window, &mut gpui::App)>;

#[allow(clippy::too_many_arguments)]
pub fn render_device_info_view(
    state: &DeviceInfoViewState,
    name: &str,
    kind: Kind,
    status: Option<&DeviceStatus>,
    engine_version: Option<&str>,
    leds: Option<usize>,
    theme: &SwatchTheme,
    on_action: DeviceInfoHandler,
) -> gpui::Div {
    let kind_label = match kind {
        Kind::Keyboard => "Keyboard",
        Kind::Mouse => "Mouse",
        Kind::Mousemat => "Mouse mat",
        Kind::Headset => "Headset",
        Kind::Other => "Device",
    };
    let status_text = match (engine_version.is_some(), status) {
        (false, _) => "Engine not running".into(),
        (true, Some(s)) if s.errors > 0 => {
            format!("Connected, {} error{}", s.errors, if s.errors == 1 { "" } else { "s" })
        }
        (true, Some(_)) => "Connected".into(),
        (true, None) => "Not connected".into(),
    };
    let link_text = status
        .map(|s| {
            let mut chs = s.connection.chars();
            match chs.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), chs.as_str()),
                None => "—".into(),
            }
        })
        .unwrap_or_else(|| "—".into());

    let mut device_card = section_card(theme)
        .child(section_title("Device", theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(13.0))
                .child(div().text_color(theme.ink_3).child("Status"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(status_dot(status.is_some(), status.is_some_and(|s| s.errors > 0), theme))
                        .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(status_text)),
                ),
        )
        .child(kv_row("Kind", kind_label.into(), theme))
        .child(kv_row("Link", link_text, theme));
    if let Some(d) = &state.details {
        if let Some(layout) = &d.layout {
            device_card = device_card.child(kv_row("Keyboard layout", layout.clone(), theme));
        }
        if let Some(variant) = &d.variant {
            device_card = device_card.child(kv_row("Colour", variant.clone(), theme));
        }
    }
    if let Some(n) = leds {
        device_card = device_card.child(kv_row("LEDs", n.to_string(), theme));
    }
    if let Some(s) = status {
        device_card = device_card.child(kv_row("Lighting updates", format!("{:.0} per second", s.fps), theme));
    }

    let mut cap_card = section_card(theme).child(section_title("What uncoil can do with it", theme));
    if let Some(info) = &state.info {
        let mut feats = div().flex().flex_wrap().gap(px(6.0));
        for &f in &info.features {
            feats = feats.child(
                div()
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(RADIUS_MD))
                    .bg(theme.surface_2)
                    .border_1()
                    .border_color(theme.seam)
                    .text_size(px(12.0))
                    .text_color(theme.ink_2)
                    .child(feature_name(f)),
            );
        }
        cap_card = cap_card.child(feats);
    } else {
        cap_card =
            cap_card.child(hint_text("Connect the device while the engine runs to see its capabilities.", theme));
    }
    if let Some(p) = &state.profiles {
        let active_txt = p.active.map(|a| format!(", profile {a} active")).unwrap_or_default();
        cap_card = cap_card
            .child(hint_text(format!("Onboard profiles: {} of {} slots in use{active_txt}.", p.count, p.max), theme));
    }

    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(page_title(short_name(name).to_string(), theme))
        .child(device_card)
        .child(cap_card);

    // Experimental checks card
    let is_exp = state.info.as_ref().is_some_and(|i| i.support == Support::Experimental);
    if is_exp {
        let mut exp = section_card(theme)
            .child(section_title("Experimental", theme))
            .child(hint_text(
                "Set up from OpenRazer and OpenRGB data. Nobody has confirmed it on this device yet. Read-only checks run before any onboard write is allowed.",
                theme,
            ));
        if let Some(caps) = &state.caps {
            for c in caps.checks.iter().filter(|c| c.state != CheckState::NotNeeded) {
                exp = exp.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .text_size(px(12.5))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(status_dot(c.state == CheckState::Passed, c.state == CheckState::Failed, theme))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.ink)
                                        .child(feature_name(c.feature)),
                                )
                                .child(
                                    div()
                                        .text_color(theme.ink_3)
                                        .child(format!("Reads {}", check_reads(c.feature, kind))),
                                ),
                        )
                        .child(div().text_color(theme.ink_2).child(state_name(c.state))),
                );
            }
        }
        if let Some(err) = &state.error {
            exp = exp.child(outcome_line(err.clone(), true, theme));
        }
        let ar = on_action.clone();
        exp = exp.child(
            quiet_button(
                "info-run-checks",
                if state.checking { "Checking…" } else { "Run checks" },
                state.checking,
                theme,
            )
            .on_click(move |_, w, cx| ar(DeviceInfoAction::RunChecks, w, cx)),
        );
        root = root.child(exp);
    }

    // Collapsed-by-default Technical details disclosure
    let pid = status
        .map(|s| s.product_id)
        .or_else(|| state.info.as_ref().map(|i| i.product_id))
        .map(|p| format!("0x{p:04X}"))
        .unwrap_or_else(|| "—".into());
    let fw = state.details.as_ref().and_then(|d| d.firmware.clone()).unwrap_or_else(|| "—".into());
    let diag = state.diagnostics_text(status, engine_version, leds);
    let ac = on_action.clone();
    let diag_copy = diag.clone();
    let tech_body = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(kv_row("Device ID", state.device_id.clone(), theme))
        .child(kv_row("USB product ID", pid, theme))
        .child(kv_row("Firmware version", fw, theme))
        .when_some(state.details.as_ref().and_then(|d| d.layout_code), |s, code| {
            s.child(kv_row("Layout code", code.to_string(), theme))
        })
        .child(kv_row("Busy retries", status.map(|s| s.busy_retries.to_string()).unwrap_or_else(|| "—".into()), theme))
        .child(kv_row("Errors", status.map(|s| s.errors.to_string()).unwrap_or_else(|| "—".into()), theme))
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.seam)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.ink_3)
                                .child("Diagnostics"),
                        )
                        .child(
                            quiet_button("info-copy-diag", if state.copied { "Copied" } else { "Copy" }, false, theme)
                                .h(px(26.0))
                                .px(px(10.0))
                                .on_click(move |_, w, cx| {
                                    ac(DeviceInfoAction::CopyDiagnostics(diag_copy.clone()), w, cx)
                                }),
                        ),
                )
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(RADIUS_MD))
                        .bg(theme.raised)
                        .border_1()
                        .border_color(theme.seam)
                        .text_size(px(11.5))
                        .text_color(theme.ink_2)
                        .child(diag),
                ),
        )
        .into_any_element();

    let at = on_action;
    root = root.child(disclosure(
        "tech-details",
        "Technical details",
        state.tech_open,
        theme,
        move |open, w, cx| at(DeviceInfoAction::ToggleTech(open), w, cx),
        tech_body,
    ));

    root
}
