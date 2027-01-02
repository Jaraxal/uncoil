//! Desk → Looks view: saved lighting presets stored in `config.json` (`Config::looks`).
//! Switch with a click, save current lighting, rename, replace, delete with one-step undo,
//! share/import `.look.json` files natively, and (on non-macOS) associate foreground programs.

use gpui::{FocusHandle, FontWeight, KeyDownEvent, ParentElement, Role, Styled, Window, div, prelude::*, px};
use std::rc::Rc;
use uncoil_core::config::Config;
use uncoil_core::effect::Effect;
use uncoil_core::ipc::Program;
use uncoil_core::look::{Look, MAX_NAME};

use crate::art::catalog::effect_meta;
use crate::canvas::effect_swatch::mini_effect_swatch;
use crate::components::primitives::{
    PersistenceScope, apply_text_key, field_label, hint_text, outcome_line, page_title, primary_button, quiet_button,
    scope_badge, section_card, section_title, text_input_box,
};
use crate::theme::{RADIUS_LG, RADIUS_MD, STACK_BREAKPOINT, SwatchTheme};
use crate::tray::kind_of;

#[derive(Debug, Clone)]
pub struct LookUndoSnapshot {
    pub text: String,
    pub effect: Effect,
    pub brightness: f32,
    pub saturation: f32,
    pub looks: Vec<Look>,
}

#[derive(Debug, Clone, Default)]
pub struct LooksViewState {
    pub open_name: Option<String>,
    pub rename_draft: String,
    pub program_draft: String,
    pub running_programs: Vec<Program>,
    pub undo_snapshot: Option<LookUndoSnapshot>,
    pub outcome: Option<(String, bool)>,
}

#[derive(Debug, Clone)]
pub enum LooksAction {
    Apply(String),
    ToggleDetails(String),
    SaveCurrent,
    ImportPrompt,
    Export(String),
    RenameDraft(String),
    CommitRename,
    Replace(String),
    Delete(String),
    Undo,
    RefreshPrograms,
    ProgramDraft(String),
    AddProgram(String),
    RemoveProgram(String),
}

pub type LooksHandler = Rc<dyn Fn(LooksAction, &mut Window, &mut gpui::App)>;

pub fn program_key(p: &str) -> String {
    let base = p.rsplit(['/', '\\']).next().unwrap_or(p).trim().to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_string()
}

pub fn describe_look(look: &Look) -> String {
    match &look.effect {
        Effect::Studio { layers } => {
            let n = layers.len();
            format!("{n} {}", if n == 1 { "layer" } else { "layers" })
        }
        other => {
            let k = kind_of(other).unwrap_or_default();
            effect_meta(&k).map(|m| m.label.to_string()).unwrap_or(k)
        }
    }
}

/// Deduplicated look name within `MAX_NAME` characters (`"Fire"`, `"Fire 2"`, ...).
pub fn free_name(config: &Config, wanted: &str, exclude_idx: Option<usize>) -> String {
    let trimmed: String = wanted.trim().chars().take(MAX_NAME).collect();
    let base = if trimmed.trim().is_empty() { "Look".to_string() } else { trimmed.trim().to_string() };
    let taken = |candidate: &str| {
        config.looks.iter().enumerate().any(|(i, l)| Some(i) != exclude_idx && l.name.eq_ignore_ascii_case(candidate))
    };
    if !taken(&base) {
        return base;
    }
    let stem: String = base.chars().take(MAX_NAME.saturating_sub(4)).collect();
    let stem = stem.trim_end();
    for i in 2..10_000 {
        let cand = format!("{stem} {i}");
        if !taken(&cand) {
            return cand;
        }
    }
    format!("{stem} x")
}

fn snapshot_before(config: &Config, text: String) -> LookUndoSnapshot {
    LookUndoSnapshot {
        text,
        effect: config.effect.clone(),
        brightness: config.brightness,
        saturation: config.saturation,
        looks: config.looks.clone(),
    }
}

pub fn apply_look(state: &mut LooksViewState, config: &mut Config, name: &str) -> bool {
    let Some(look) = config.looks.iter().find(|l| l.name == name).cloned() else { return false };
    state.open_name = Some(look.name.clone());
    state.rename_draft = look.name.clone();
    if config.shows(&look) {
        return false;
    }
    let already_saved = config.looks.iter().any(|l| config.shows(l));
    state.undo_snapshot = if already_saved {
        None
    } else {
        Some(snapshot_before(
            config,
            format!("Switched to {}. The lighting you had wasn't saved as a look.", look.name),
        ))
    };
    config.effect = look.effect;
    config.brightness = look.brightness.clamp(0.0, 1.0);
    config.saturation = look.saturation.clamp(0.0, 1.0);
    true
}

pub fn save_current_look(state: &mut LooksViewState, config: &mut Config) -> String {
    let base_kind = match &config.effect {
        Effect::Studio { layers } => {
            layers.first().and_then(|l| kind_of(&l.effect)).unwrap_or_else(|| "off".to_string())
        }
        other => kind_of(other).unwrap_or_default(),
    };
    let label = effect_meta(&base_kind).map(|m| m.label).unwrap_or("Look");
    let name = free_name(config, label, None);
    config.looks.push(Look {
        name: name.clone(),
        effect: config.effect.clone(),
        brightness: config.brightness.clamp(0.0, 1.0),
        saturation: config.saturation.clamp(0.0, 1.0),
        programs: Vec::new(),
    });
    state.open_name = Some(name.clone());
    state.rename_draft = name.clone();
    state.undo_snapshot = None;
    name
}

pub fn import_look(state: &mut LooksViewState, config: &mut Config, look: Look) -> String {
    let name = free_name(config, &look.name, None);
    config.looks.push(Look { name: name.clone(), programs: Vec::new(), ..look });
    state.open_name = Some(name.clone());
    state.rename_draft = name.clone();
    state.undo_snapshot = None;
    name
}

pub fn replace_look(state: &mut LooksViewState, config: &mut Config, name: &str) -> bool {
    let Some(idx) = config.looks.iter().position(|l| l.name == name) else { return false };
    state.undo_snapshot = Some(snapshot_before(config, format!("{name} is now the lighting on your desk.")));
    let l = &mut config.looks[idx];
    l.effect = config.effect.clone();
    l.brightness = config.brightness.clamp(0.0, 1.0);
    l.saturation = config.saturation.clamp(0.0, 1.0);
    true
}

pub fn delete_look(state: &mut LooksViewState, config: &mut Config, name: &str) -> bool {
    let Some(idx) = config.looks.iter().position(|l| l.name == name) else { return false };
    state.undo_snapshot = Some(snapshot_before(config, format!("Deleted {name}.")));
    config.looks.remove(idx);
    if state.open_name.as_deref() == Some(name) {
        state.open_name = None;
        state.rename_draft.clear();
    }
    true
}

pub fn rename_look(state: &mut LooksViewState, config: &mut Config, old_name: &str, wanted: &str) -> bool {
    if wanted.trim().is_empty() {
        return false;
    }
    let Some(idx) = config.looks.iter().position(|l| l.name == old_name) else { return false };
    let next = free_name(config, wanted, Some(idx));
    if next == old_name {
        state.rename_draft = old_name.to_string();
        return false;
    }
    config.looks[idx].name = next.clone();
    state.open_name = Some(next.clone());
    state.rename_draft = next;
    state.undo_snapshot = None;
    true
}

pub fn add_program(state: &mut LooksViewState, config: &mut Config, look_name: &str, program: &str) -> bool {
    let key = program_key(program);
    if key.is_empty() {
        return false;
    }
    let Some(target_idx) = config.looks.iter().position(|l| l.name == look_name) else { return false };
    for l in &mut config.looks {
        l.programs.retain(|p| program_key(p) != key);
    }
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program).trim();
    let normalized = if file.to_ascii_lowercase().ends_with(".exe") { file.to_string() } else { format!("{file}.exe") };
    config.looks[target_idx].programs.push(normalized);
    state.program_draft.clear();
    state.undo_snapshot = None;
    true
}

pub fn remove_program(state: &mut LooksViewState, config: &mut Config, look_name: &str, program: &str) -> bool {
    let Some(l) = config.looks.iter_mut().find(|l| l.name == look_name) else { return false };
    let before = l.programs.len();
    l.programs.retain(|p| p != program);
    if l.programs.len() != before {
        state.undo_snapshot = None;
        true
    } else {
        false
    }
}

pub fn undo_look_change(state: &mut LooksViewState, config: &mut Config) -> bool {
    let Some(snap) = state.undo_snapshot.take() else { return false };
    config.effect = snap.effect;
    config.brightness = snap.brightness;
    config.saturation = snap.saturation;
    config.looks = snap.looks;
    if let Some(open) = state.open_name.as_deref()
        && !config.looks.iter().any(|l| l.name == open)
    {
        state.open_name = None;
        state.rename_draft.clear();
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn render_looks_view(
    state: &LooksViewState,
    config: &Config,
    auto_look: Option<&str>,
    name_focus: &FocusHandle,
    program_focus: &FocusHandle,
    viewport_w: f32,
    theme: &SwatchTheme,
    on_action: LooksHandler,
) -> gpui::Div {
    let saved = config.looks.iter().any(|l| config.shows(l));
    let open_look = state.open_name.as_deref().and_then(|n| config.looks.iter().find(|l| l.name == n));

    let a_imp = on_action.clone();
    let a_save = on_action.clone();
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
                .child(page_title("Looks", theme))
                .child(scope_badge(PersistenceScope::Computer, theme)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    quiet_button("looks-import", "Open a look file", false, theme)
                        .h(px(30.0))
                        .px(px(12.0))
                        .on_click(move |_, w, cx| a_imp(LooksAction::ImportPrompt, w, cx)),
                )
                .child(if saved {
                    quiet_button("looks-save", "Save current lighting", false, theme)
                        .h(px(30.0))
                        .px(px(12.0))
                        .on_click(move |_, w, cx| a_save(LooksAction::SaveCurrent, w, cx))
                } else {
                    primary_button("looks-save", "Save current lighting", false, theme)
                        .h(px(30.0))
                        .px(px(12.0))
                        .on_click(move |_, w, cx| a_save(LooksAction::SaveCurrent, w, cx))
                }),
        );

    let mut stage = div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(12.0));
    stage = stage.child(hint_text("Lighting you've saved. Click a look to put it on your desk.", theme));

    if let Some(undo) = &state.undo_snapshot {
        let a_undo = on_action.clone();
        stage = stage.child(
            div()
                .id("looks-undo-bar")
                .role(Role::Status)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .p(px(10.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(theme.seam_2)
                .bg(theme.surface)
                .child(div().text_size(px(12.5)).text_color(theme.ink_2).child(undo.text.clone()))
                .child(
                    quiet_button("looks-undo", "Undo", false, theme)
                        .h(px(26.0))
                        .px(px(10.0))
                        .on_click(move |_, w, cx| a_undo(LooksAction::Undo, w, cx)),
                ),
        );
    }

    if let Some((txt, bad)) = &state.outcome {
        stage = stage.child(outcome_line(txt.clone(), *bad, theme));
    }

    if config.looks.is_empty() {
        stage = stage.child(section_card(theme).child(hint_text(
            "No looks yet. Set up your lighting on the Lighting or Studio page, then save it here to come back to it with one click.",
            theme,
        )));
    } else {
        let mut grid = div().flex().flex_row().flex_wrap().gap(px(10.0));
        for (idx, look) in config.looks.iter().enumerate() {
            let active = config.shows(look);
            let is_auto = auto_look == Some(look.name.as_str());
            let is_open = state.open_name.as_deref() == Some(look.name.as_str());
            let a_apply = on_action.clone();
            let a_det = on_action.clone();
            let name_apply = look.name.clone();
            let name_det = look.name.clone();
            let mut subtitle = describe_look(look);
            if !look.programs.is_empty() {
                let names: Vec<String> = look.programs.iter().map(|p| program_key(p)).collect();
                subtitle = format!("{subtitle} · {}", names.join(", "));
            }
            let surf = theme.surface;
            let surf2 = theme.surface_2;
            let seam = theme.seam;
            let select = theme.select;

            grid = grid.child(
                div()
                    .id(("look-card", idx))
                    .role(Role::Button)
                    .aria_label(format!("{}, {}", look.name, subtitle))
                    .focusable()
                    .tab_stop(true)
                    .w(px(210.0))
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(if active { select } else { seam })
                    .when(active, |s| s.border_2().border_color(select))
                    .bg(surf)
                    .hover(move |h| h.bg(surf2))
                    .focus_visible(move |f| f.border_2().border_color(select))
                    .on_click(move |_, w, cx| a_apply(LooksAction::Apply(name_apply.clone()), w, cx))
                    .child(mini_effect_swatch(look.effect.clone(), 192.0, 72.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .min_w(px(0.0))
                                    .flex_1()
                                    .when(active, |s| {
                                        s.child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.ok)
                                                .child("✓"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.ink)
                                            .child(look.name.clone()),
                                    ),
                            )
                            .child(
                                quiet_button(("look-details", idx), "Details", false, theme)
                                    .h(px(24.0))
                                    .px(px(8.0))
                                    .flex_shrink_0()
                                    .when(is_open, |s| s.border_color(theme.select).bg(theme.surface_2))
                                    .on_click(move |_, w, cx| {
                                        cx.stop_propagation();
                                        a_det(LooksAction::ToggleDetails(name_det.clone()), w, cx);
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if is_auto { theme.ink } else { theme.ink_3 })
                            .child(if is_auto { format!("Showing now · {subtitle}") } else { subtitle }),
                    ),
            );
        }
        stage = stage.child(grid);
    }

    // Right details panel
    let mut panel = section_card(theme)
        .when(viewport_w < STACK_BREAKPOINT, |s| s.w_full())
        .when(viewport_w >= STACK_BREAKPOINT, |s| s.w(px(310.0)))
        .flex_shrink_0()
        .overflow_hidden();

    if let Some(open) = open_look {
        let on_desk = config.shows(open);
        let draft = state.rename_draft.clone();
        let a_ren_buf = on_action.clone();
        let a_ren_ok = on_action.clone();
        let a_rep = on_action.clone();
        let a_exp = on_action.clone();
        let a_del = on_action.clone();
        let name_rep = open.name.clone();
        let name_exp = open.name.clone();
        let name_del = open.name.clone();

        panel = panel.child(section_title("Look details", theme)).child(field_label("Name", theme)).child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_1().min_w(px(0.0)).child(text_input_box(
                    "looks-name-input",
                    "Look name",
                    "Name…",
                    &state.rename_draft,
                    name_focus,
                    theme,
                    move |ev: &KeyDownEvent, w, cx| {
                        if ev.keystroke.key == "enter" {
                            cx.stop_propagation();
                            a_ren_buf(LooksAction::CommitRename, w, cx);
                            return;
                        }
                        let mut next = draft.clone();
                        if apply_text_key(&mut next, ev) {
                            let clamped: String = next.chars().take(MAX_NAME).collect();
                            cx.stop_propagation();
                            a_ren_buf(LooksAction::RenameDraft(clamped), w, cx);
                        }
                    },
                )))
                .child(
                    quiet_button("looks-rename-save", "Rename", state.rename_draft.trim().is_empty(), theme)
                        .h(px(34.0))
                        .px(px(10.0))
                        .flex_shrink_0()
                        .on_click(move |_, w, cx| a_ren_ok(LooksAction::CommitRename, w, cx)),
                ),
        );

        #[cfg(not(target_os = "macos"))]
        {
            let mut prog_sec = div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme.seam)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(section_title("Switch on for a program", theme))
                .child(hint_text(
                    "While one of these is in front, your desk shows this look. After that it goes back to what you had.",
                    theme,
                ));
            for (pi, prog) in open.programs.iter().enumerate() {
                let ap_rm = on_action.clone();
                let p_rm = prog.clone();
                prog_sec = prog_sec.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(RADIUS_MD))
                        .bg(theme.raised)
                        .child(div().text_size(px(12.5)).text_color(theme.ink).child(prog.clone()))
                        .child(
                            quiet_button(("look-prog-rm", pi), "Remove", false, theme)
                                .h(px(24.0))
                                .px(px(8.0))
                                .on_click(move |_, w, cx| ap_rm(LooksAction::RemoveProgram(p_rm.clone()), w, cx)),
                        ),
                );
            }
            let pdraft = state.program_draft.clone();
            let pdraft_add = state.program_draft.clone();
            let a_pbuf = on_action.clone();
            let a_padd = on_action.clone();
            let a_pref = on_action.clone();
            prog_sec = prog_sec.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().min_w(px(0.0)).child(text_input_box(
                        "looks-prog-input",
                        "Program executable",
                        "Such as game.exe",
                        &state.program_draft,
                        program_focus,
                        theme,
                        move |ev: &KeyDownEvent, w, cx| {
                            if ev.keystroke.key == "enter" {
                                cx.stop_propagation();
                                a_pbuf(LooksAction::AddProgram(pdraft.clone()), w, cx);
                                return;
                            }
                            let mut next = pdraft.clone();
                            if apply_text_key(&mut next, ev) {
                                cx.stop_propagation();
                                a_pbuf(LooksAction::ProgramDraft(next), w, cx);
                            }
                        },
                    )))
                    .child(
                        quiet_button("looks-prog-add", "Add", state.program_draft.trim().is_empty(), theme)
                            .h(px(34.0))
                            .px(px(10.0))
                            .flex_shrink_0()
                            .on_click(move |_, w, cx| a_padd(LooksAction::AddProgram(pdraft_add.clone()), w, cx)),
                    ),
            );
            if !state.running_programs.is_empty() {
                let mut chips = div().flex().flex_wrap().gap(px(4.0));
                for (ri, rp) in state.running_programs.iter().take(12).enumerate() {
                    let a_rp = on_action.clone();
                    let exe = rp.exe.clone();
                    chips = chips.child(
                        quiet_button(("look-prog-pick", ri), exe.clone(), false, theme)
                            .h(px(24.0))
                            .px(px(8.0))
                            .on_click(move |_, w, cx| a_rp(LooksAction::AddProgram(exe.clone()), w, cx)),
                    );
                }
                prog_sec = prog_sec.child(chips);
            }
            prog_sec = prog_sec.child(
                quiet_button("looks-prog-refresh", "Refresh running programs", false, theme)
                    .h(px(26.0))
                    .px(px(8.0))
                    .on_click(move |_, w, cx| a_pref(LooksAction::RefreshPrograms, w, cx)),
            );
            panel = panel.child(prog_sec);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = program_focus;
        }

        panel = panel
            .child(
                div()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(theme.seam)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        quiet_button("looks-replace", "Replace with current lighting", on_desk, theme)
                            .on_click(move |_, w, cx| a_rep(LooksAction::Replace(name_rep.clone()), w, cx)),
                    )
                    .child(
                        quiet_button("looks-export", "Save as a file to share", false, theme)
                            .on_click(move |_, w, cx| a_exp(LooksAction::Export(name_exp.clone()), w, cx)),
                    )
                    .child(
                        quiet_button("looks-delete", "Delete", false, theme)
                            .on_click(move |_, w, cx| a_del(LooksAction::Delete(name_del.clone()), w, cx)),
                    ),
            )
            .child(hint_text(
                if cfg!(target_os = "macos") {
                    "A shared file holds the name and the lighting."
                } else {
                    "A shared file holds the name and the lighting, not your programs."
                },
                theme,
            ));
    } else {
        panel = panel.child(section_title("About looks", theme)).child(hint_text(
            if cfg!(target_os = "macos") {
                "A look keeps the effect, brightness and saturation, including different effects per device. Open a look's details to rename or share it. The menu bar lists your looks too."
            } else {
                "A look keeps the effect, brightness and saturation, including different effects per device. Open a look's details to rename or share it, or to switch it on for a game or app. The tray menu lists your looks too."
            },
            theme,
        ));
    }

    let body = if viewport_w < STACK_BREAKPOINT {
        div().flex().flex_col().gap(px(16.0)).child(stage).child(panel)
    } else {
        div().flex().flex_row().items_start().gap(px(18.0)).child(stage).child(panel)
    };
    div().flex().flex_col().gap(px(16.0)).child(header).child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_crud_undo_programs_and_file_roundtrip() {
        let mut cfg = Config { effect: Effect::Off, brightness: 0.4, saturation: 0.8, ..Config::default() };
        let mut st = LooksViewState::default();

        let n1 = save_current_look(&mut st, &mut cfg);
        assert_eq!(n1, "Off");
        let n2 = save_current_look(&mut st, &mut cfg);
        assert_eq!(n2, "Off 2");
        assert_eq!(cfg.looks.len(), 2);

        assert!(rename_look(&mut st, &mut cfg, "Off", "Reading"));
        assert_eq!(cfg.looks[0].name, "Reading");
        assert_eq!(st.open_name.as_deref(), Some("Reading"));

        assert!(add_program(&mut st, &mut cfg, "Reading", r"C:\Games\Witcher3.EXE"));
        assert!(add_program(&mut st, &mut cfg, "Off 2", "witcher3"));
        assert!(cfg.looks[0].programs.is_empty(), "program moves exclusively to newest look");
        assert_eq!(cfg.looks[1].programs, vec!["witcher3.exe"]);
        assert!(remove_program(&mut st, &mut cfg, "Off 2", "witcher3.exe"));

        let json = cfg.looks[0].to_file();
        let parsed = Look::from_file(&json).unwrap();
        assert_eq!(parsed.name, "Reading");
        assert!(parsed.programs.is_empty());

        cfg.brightness = 0.9;
        assert!(apply_look(&mut st, &mut cfg, "Reading"));
        assert!((cfg.brightness - 0.4).abs() < 1e-6);
        assert!(undo_look_change(&mut st, &mut cfg));
        assert!((cfg.brightness - 0.9).abs() < 1e-6);

        assert!(replace_look(&mut st, &mut cfg, "Reading"));
        assert!((cfg.looks[0].brightness - 0.9).abs() < 1e-6);

        assert!(delete_look(&mut st, &mut cfg, "Reading"));
        assert_eq!(cfg.looks.len(), 1);
        assert!(undo_look_change(&mut st, &mut cfg));
        assert_eq!(cfg.looks.len(), 2);
    }
}
