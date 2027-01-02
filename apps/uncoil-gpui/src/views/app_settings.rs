//! Settings → App view: live Theme override, tray / menu bar behaviour, start-at-login,
//! and wireless battery notification preferences (`app.json`).

use gpui::{ParentElement, Styled, Window, div, px};
use std::rc::Rc;

use crate::components::primitives::{
    PersistenceScope, field_label, hint_text, outcome_line, page_title, scope_badge, section_card, section_title,
    segmented_control, slider_row, toggle_switch,
};
use crate::settings::{AppSettings, THRESHOLD_RANGE, Theme};
use crate::theme::SwatchTheme;

#[derive(Debug, Clone)]
pub enum AppSettingsAction {
    SetTheme(Theme),
    SetCloseToTray(bool),
    SetStartInTray(bool),
    SetBatteryNotifications(bool),
    SetBatteryThreshold(u8),
}

pub type AppSettingsHandler = Rc<dyn Fn(AppSettingsAction, &mut Window, &mut gpui::App)>;

pub fn render_app_settings_view(
    settings: &AppSettings,
    error: Option<&str>,
    theme: &SwatchTheme,
    on_action: AppSettingsHandler,
) -> gpui::Div {
    let is_mac = cfg!(target_os = "macos");
    let os_name = if is_mac { "macOS" } else { "Windows" };
    let tray_word = if is_mac { "menu bar icon" } else { "tray icon" };
    let a_th = on_action.clone();
    let a_ctt = on_action.clone();
    let a_sit = on_action.clone();
    let a_bat = on_action.clone();
    let a_thr = on_action;

    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .max_w(px(720.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(page_title("App", theme))
                .child(scope_badge(PersistenceScope::Computer, theme)),
        )
        .child(
            section_card(theme)
                .child(section_title("Appearance", theme))
                .child(field_label("Theme", theme))
                .child(
                    div().max_w(px(300.0)).child(segmented_control(
                        "settings-theme",
                        "Theme",
                        &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")],
                        settings.theme,
                        theme,
                        move |t, w, cx| a_th(AppSettingsAction::SetTheme(t), w, cx),
                    )),
                )
                .child(hint_text(format!("Follow {os_name} automatically, or keep the window light or dark."), theme)),
        )
        .child(
            section_card(theme)
                .child(section_title(if is_mac { "Menu bar icon" } else { "Tray icon" }, theme))
                .child(toggle_switch(
                    "settings-close-tray",
                    if is_mac {
                        "Keep uncoil in the menu bar when the window closes"
                    } else {
                        "Keep uncoil in the tray when the window closes"
                    },
                    Some(
                        if settings.start_in_tray {
                            format!("Kept on while starting in the {tray_word} is enabled.")
                        } else {
                            format!("Closing the window hides it instead of quitting. The {tray_word} opens it again and switches the desk effect.")
                        }
                        .into(),
                    ),
                    settings.close_to_tray || settings.start_in_tray,
                    settings.start_in_tray,
                    theme,
                    move |v, w, cx| a_ctt(AppSettingsAction::SetCloseToTray(v), w, cx),
                ))
                .child(toggle_switch(
                    "settings-start-tray",
                    if is_mac { "Start in the menu bar at login" } else { "Start in the tray when Windows starts" },
                    Some(format!("Opens hidden in the {tray_word} when you sign in, and stays there when the window closes.").into()),
                    settings.start_in_tray,
                    false,
                    theme,
                    move |v, w, cx| a_sit(AppSettingsAction::SetStartInTray(v), w, cx),
                )),
        )
        .child(
            section_card(theme)
                .child(section_title("Battery notifications", theme))
                .child(toggle_switch(
                    "settings-bat-notify",
                    "Tell me when a wireless device needs charging",
                    Some("Checks every 10 minutes while uncoil is open or in the tray. One notice at the level below, one more at 10%, and one at 100%.".into()),
                    settings.battery_notifications,
                    false,
                    theme,
                    move |v, w, cx| a_bat(AppSettingsAction::SetBatteryNotifications(v), w, cx),
                ))
                .child(slider_row(
                    "settings-bat-threshold",
                    "Warn at",
                    format!("{}%", settings.battery_threshold),
                    f32::from(THRESHOLD_RANGE.0),
                    f32::from(THRESHOLD_RANGE.1),
                    5.0,
                    f32::from(settings.battery_threshold),
                    Some(("15%", "50%")),
                    !settings.battery_notifications,
                    theme,
                    move |v, w, cx| a_thr(AppSettingsAction::SetBatteryThreshold(v.round() as u8), w, cx),
                )),
        );

    if let Some(err) = error {
        root = root.child(outcome_line(format!("Couldn't save these settings. {err}"), true, theme));
    }

    root
}
