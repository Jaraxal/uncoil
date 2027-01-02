//! Settings → Engine view: status, version match, resource footprint, conflicts,
//! Start/Restart controls, Open config folder, and collapsed redacted `uncoild.log` tail.

use gpui::{FontWeight, ParentElement, Styled, Window, div, prelude::*, px};
use std::rc::Rc;
use uncoil_core::build_info;
use uncoil_core::config::Status;

use crate::components::primitives::{
    disclosure, hint_text, outcome_line, page_title, primary_button, quiet_button, section_card, section_title,
    status_dot,
};
use crate::daemon::{EngineAction, EngineLog};
use crate::theme::{RADIUS_MD, SwatchTheme};

#[derive(Debug, Clone, Default)]
pub struct EngineViewState {
    pub log_open: bool,
    pub log: Option<EngineLog>,
    pub log_error: Option<String>,
    pub action_message: Option<(String, bool)>,
    pub busy: bool,
    pub copied: bool,
}

#[derive(Debug, Clone)]
pub enum EngineViewAction {
    Control(EngineAction),
    RetryConnection,
    OpenConfigDir,
    ToggleLog(bool),
    RefreshLog,
    CopyDiagnostics(String),
}

fn kv_row(k: &'static str, v: String, theme: &SwatchTheme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(13.0))
        .child(div().text_color(theme.ink_3).child(k))
        .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(v))
}

pub type EngineViewHandler = Rc<dyn Fn(EngineViewAction, &mut Window, &mut gpui::App)>;

pub fn render_engine_view(
    state: &EngineViewState,
    status: Option<&Status>,
    status_known: bool,
    pipe_reachable: bool,
    pipe_name: &str,
    theme: &SwatchTheme,
    on_action: EngineViewHandler,
) -> gpui::Div {
    let running = status.is_some();
    let engine_label = if !status_known {
        "Checking…"
    } else if running {
        "Running"
    } else {
        "Not running"
    };
    let pipe_label = if pipe_reachable { "Connected" } else { "Not answering" };
    let mem_txt = status
        .filter(|s| s.memory_bytes > 0)
        .map(|s| format!("{:.1} MB", s.memory_bytes as f64 / 1_048_576.0))
        .unwrap_or_else(|| "—".into());
    let cpu_txt = status.map(|s| format!("{:.1}% of one core", s.cpu_percent)).unwrap_or_else(|| "—".into());
    let app_build = build_info::build_option();
    let app_ver = build_info::full_version();
    let eng_ver = status
        .map(|s| {
            if s.build.as_deref().is_some_and(|b| !b.trim().is_empty()) {
                build_info::version_with_build(&s.version, s.build.as_deref())
            } else {
                format!("{} (no build info)", s.version)
            }
        })
        .unwrap_or_else(|| "—".into());
    let version_matches =
        status.map(|s| build_info::matches(&s.version, s.build.as_deref(), build_info::VERSION, app_build.as_deref()));

    let a_ctl = on_action.clone();
    let a_retry = on_action.clone();
    let a_dir = on_action.clone();
    let a_log_toggle = on_action.clone();
    let a_log_refresh = on_action.clone();
    let a_copy = on_action;

    let diag = format!(
        "App version: {app_ver}\nEngine status: {engine_label}\nEngine version: {eng_ver}\nPipe: {pipe_label}\nMemory: {mem_txt}\nCPU: {cpu_txt}\nDevices: {}",
        status.map(|s| s.devices.len()).unwrap_or(0)
    );
    let diag_copy = diag.clone();

    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .max_w(px(760.0))
        .child(page_title("Engine", theme))
        .child(
            section_card(theme)
                .child(section_title("Status", theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(13.0))
                        .child(div().text_color(theme.ink_3).child("Engine"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .child(status_dot(running, status_known && !running, theme))
                                .child(div().font_weight(FontWeight::MEDIUM).text_color(theme.ink).child(engine_label)),
                        ),
                )
                .child(kv_row("App version", app_ver, theme))
                .child(kv_row(
                    "Engine version",
                    match version_matches {
                        Some(true) => format!("{eng_ver} (matches app)"),
                        Some(false) => format!("{eng_ver} (build differs — update or restart)"),
                        None => eng_ver,
                    },
                    theme,
                ))
                .child(kv_row("Control pipe", pipe_label.into(), theme))
                .child(kv_row("Endpoint", pipe_name.into(), theme))
                .child(kv_row("Memory", mem_txt, theme))
                .child(kv_row("CPU", cpu_txt, theme)),
        )
        .child(
            section_card(theme)
                .child(section_title("Controls", theme))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(if running {
                            quiet_button("engine-restart", "Restart engine", state.busy, theme).on_click(
                                move |_, w, cx| a_ctl(EngineViewAction::Control(EngineAction::Restart), w, cx),
                            )
                        } else {
                            primary_button("engine-start", "Start engine", state.busy, theme)
                                .on_click(move |_, w, cx| a_ctl(EngineViewAction::Control(EngineAction::Start), w, cx))
                        })
                        .child(
                            quiet_button("engine-retry", "Retry connection", false, theme)
                                .on_click(move |_, w, cx| a_retry(EngineViewAction::RetryConnection, w, cx)),
                        )
                        .child(
                            quiet_button("engine-open-dir", "Open config folder", false, theme)
                                .on_click(move |_, w, cx| a_dir(EngineViewAction::OpenConfigDir, w, cx)),
                        )
                        .child(
                            quiet_button(
                                "engine-copy-diag",
                                if state.copied { "Copied" } else { "Copy diagnostics" },
                                false,
                                theme,
                            )
                            .on_click(move |_, w, cx| {
                                a_copy(EngineViewAction::CopyDiagnostics(diag_copy.clone()), w, cx)
                            }),
                        ),
                )
                .when_some(state.action_message.clone(), |s, (txt, bad)| s.child(outcome_line(txt, bad, theme))),
        );

    if let Some(s) = status
        && !s.conflicts.is_empty()
    {
        let mut c_card = section_card(theme).child(section_title("Possible conflicts", theme));
        for c in &s.conflicts {
            c_card = c_card.child(outcome_line(format!("{}: {}", c.app, c.detail), true, theme));
        }
        root = root.child(c_card);
    }

    let log_body = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(hint_text("Home folder paths are redacted automatically before display.", theme))
                .child(
                    quiet_button("engine-log-refresh", "Refresh", false, theme)
                        .h(px(26.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_log_refresh(EngineViewAction::RefreshLog, w, cx)),
                ),
        )
        .when_some(state.log_error.clone(), |s, e| s.child(outcome_line(e, true, theme)))
        .child(match &state.log {
            None => hint_text("Loading log…", theme),
            Some(l) if !l.exists => hint_text("No engine log file exists yet.", theme),
            Some(l) => div()
                .p(px(10.0))
                .rounded(px(RADIUS_MD))
                .bg(theme.raised)
                .border_1()
                .border_color(theme.seam)
                .text_size(px(11.5))
                .text_color(theme.ink_2)
                .child(l.lines.iter().rev().take(60).rev().cloned().collect::<Vec<_>>().join("\n")),
        })
        .into_any_element();

    root = root.child(disclosure(
        "engine-log-disclosure",
        "Engine log",
        state.log_open,
        theme,
        move |open, w, cx| a_log_toggle(EngineViewAction::ToggleLog(open), w, cx),
        log_body,
    ));

    let _ = diag;
    root
}
