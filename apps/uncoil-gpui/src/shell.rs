//! Main application shell: 52px top bar, conflict banners, responsive left rail,
//! keyboard shortcuts, live appearance & reduced-motion tracking, debounced/synchronous save,
//! 60 fps Desk animation loop, and background IPC orchestration.

use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyBinding, ParentElement, Pixels, Render, Role, SharedString,
    Styled, Subscription, Task, Window, actions, canvas, div, point, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use uncoil_core::build_info;
use uncoil_core::config::Status;
use uncoil_core::device::{Kind, Support};
use uncoil_core::features::Feature;
use uncoil_core::features::dial::{DialMode, DialState};
use uncoil_core::features::info::DeviceDetails;
use uncoil_core::features::keymap::{Function, Layer};
use uncoil_core::features::oled::OledState;
use uncoil_core::features::profile::ProfileInfo;
use uncoil_core::ipc::{
    ActuationDump, ActuationDumpArgs, ActuationResetArgs, ActuationSetArgs, ActuationWriteResult, Capabilities,
    Command, DeviceInfo, FeatureCheck, KeyMapping, KeyResetArgs, KeySetArgs, LayerArgs, MacroArgs, MacroCreateArgs,
    MacroDeleteArgs, MacroEntry, MacroList, MacroReplaceArgs, OledSetArgs, ProfileArgs, Program, WriteResult,
};
use uncoil_core::layout::PlacedDevice;
use uncoil_core::look::Look;

use crate::art::catalog::{
    action_name_with_macros, capture_gpui_keystroke, format_key_spec, format_macro_spec, order_modifiers,
    parse_key_mods_and_usage,
};
use crate::art::mice::spiral_cmds;
use crate::art::svg_path::build_stroke_path;
use crate::battery::{BatteryCache, short_name};
use crate::canvas::desk_preview::{DeskCache, DeskViewport};
use crate::components::primitives::{hint_text, outcome_line, primary_button, quiet_button, status_dot};
use crate::components::write_review_drawer::{StagedWriteKind, StagedWriteOutcome, StagedWriteStatus};
use crate::daemon::{self, DaemonClient, EngineAction};
use crate::settings::{self, AppSettings, Theme};
use crate::store::{ConfigStore, SAVE_DEBOUNCE, SaveError};
use crate::theme::{MotionPolicy, RADIUS_MD, RAIL_BREAKPOINT, RAIL_W_NARROW, RAIL_W_WIDE, SwatchTheme, TOP_BAR_H};
use crate::views::actuation::{
    ActuationAction, ActuationScope, ActuationViewState, format_tenths_mm, render_actuation_view,
};
use crate::views::app_settings::{AppSettingsAction, render_app_settings_view};
use crate::views::device_info::{DeviceInfoAction, DeviceInfoViewState, render_device_info_view};
use crate::views::dial_screen::{DialScreenAction, DialScreenViewState, render_dial_screen_view};
use crate::views::engine::{EngineViewAction, EngineViewState, render_engine_view};
use crate::views::keys::{KeysAction, KeysViewState, PendingKeyEdit, render_keys_view};
use crate::views::lighting::{LightingAction, LightingViewState, apply_lighting_action, render_lighting_view};
use crate::views::looks::{
    LooksAction, LooksViewState, add_program, apply_look, delete_look, import_look, remove_program, rename_look,
    render_looks_view, replace_look, save_current_look, undo_look_change,
};
use crate::views::macros::{MacrosAction, MacrosViewState, RECORD_IDLE_SECS, render_macros_view};
use crate::views::studio::{StudioAction, StudioViewState, apply_studio_action, render_studio_view};

actions!(
    uncoil_gpui,
    [QuitApp, UndoLighting, RedoLighting, OpenSettings, Tab1, Tab2, Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, Tab9,]
);

pub fn bind_shortcuts(cx: &mut App) {
    let bindings = if cfg!(target_os = "macos") {
        vec![
            KeyBinding::new("cmd-q", QuitApp, None),
            KeyBinding::new("cmd-z", UndoLighting, None),
            KeyBinding::new("cmd-shift-z", RedoLighting, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("cmd-1", Tab1, None),
            KeyBinding::new("cmd-2", Tab2, None),
            KeyBinding::new("cmd-3", Tab3, None),
            KeyBinding::new("cmd-4", Tab4, None),
            KeyBinding::new("cmd-5", Tab5, None),
            KeyBinding::new("cmd-6", Tab6, None),
            KeyBinding::new("cmd-7", Tab7, None),
            KeyBinding::new("cmd-8", Tab8, None),
            KeyBinding::new("cmd-9", Tab9, None),
        ]
    } else {
        vec![
            KeyBinding::new("ctrl-q", QuitApp, None),
            KeyBinding::new("ctrl-z", UndoLighting, None),
            KeyBinding::new("ctrl-shift-z", RedoLighting, None),
            KeyBinding::new("ctrl-y", RedoLighting, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("ctrl-1", Tab1, None),
            KeyBinding::new("ctrl-2", Tab2, None),
            KeyBinding::new("ctrl-3", Tab3, None),
            KeyBinding::new("ctrl-4", Tab4, None),
            KeyBinding::new("ctrl-5", Tab5, None),
            KeyBinding::new("ctrl-6", Tab6, None),
            KeyBinding::new("ctrl-7", Tab7, None),
            KeyBinding::new("ctrl-8", Tab8, None),
            KeyBinding::new("ctrl-9", Tab9, None),
        ]
    };
    cx.bind_keys(bindings);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveTab {
    Desk,
    Device(String),
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailPage {
    Lighting,
    Studio,
    Looks,
    Keys,
    Actuation,
    Macros,
    DialScreen,
    DeviceInfo,
    AppSettings,
    Engine,
}

pub type TraySyncCallback = Rc<dyn Fn(&ConfigStore, Option<&Status>, &mut App)>;
pub type SettingsChangedCallback = Rc<dyn Fn(&AppSettings, &mut App)>;

pub struct ShellCallbacks {
    pub on_tray_sync: TraySyncCallback,
    pub on_settings_changed: SettingsChangedCallback,
}

impl Default for ShellCallbacks {
    fn default() -> Self {
        Self { on_tray_sync: Rc::new(|_, _, _| {}), on_settings_changed: Rc::new(|_, _| {}) }
    }
}

pub struct AppShell {
    pub store: ConfigStore,
    pub settings: AppSettings,
    pub settings_error: Option<String>,
    pub daemon: DaemonClient,
    pub battery_cache: BatteryCache,
    pub status: Option<Status>,
    pub status_known: bool,
    pub pipe_devices: Vec<DeviceInfo>,
    pub pipe_reachable: bool,
    pub dismissed_conflicts: HashSet<String>,
    pub dismissed_build_mismatch: bool,

    pub active_tab: ActiveTab,
    pub active_page: RailPage,
    pub desk_cache: DeskCache,
    pub viewport: Rc<RefCell<DeskViewport>>,
    pub last_frame_at: Instant,
    pub reduced_motion: bool,

    pub lighting: LightingViewState,
    pub studio: StudioViewState,
    pub looks: LooksViewState,
    pub keys: Option<KeysViewState>,
    pub actuation: Option<ActuationViewState>,
    pub macros: Option<MacrosViewState>,
    pub dial_screen: Option<DialScreenViewState>,
    pub device_info: Option<DeviceInfoViewState>,
    pub engine_view: EngineViewState,

    pub focus_handle: FocusHandle,
    pub looks_name_focus: FocusHandle,
    pub looks_prog_focus: FocusHandle,
    pub keys_search_focus: FocusHandle,
    pub keys_capture_focus: FocusHandle,
    pub keys_review_focus: FocusHandle,
    pub actuation_save_focus: FocusHandle,
    pub actuation_restore_focus: FocusHandle,
    pub macros_name_focus: FocusHandle,
    pub macros_steps_focus: FocusHandle,
    pub macros_record_focus: FocusHandle,
    pub macros_save_focus: FocusHandle,
    pub macros_delete_focus: FocusHandle,
    pub macro_record_timer: Option<Task<()>>,
    pub dial_write_focus: FocusHandle,
    pub oled_write_focus: FocusHandle,
    pub save_task: Option<Task<()>>,
    pub poll_task: Option<Task<()>>,
    pub appearance_sub: Option<Subscription>,
    pub callbacks: ShellCallbacks,
    pub auto_poll: bool,
}

impl AppShell {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: ConfigStore,
        settings: AppSettings,
        daemon: DaemonClient,
        battery_cache: BatteryCache,
        auto_poll: bool,
        callbacks: ShellCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let looks_name_focus = cx.focus_handle();
        let looks_prog_focus = cx.focus_handle();
        let keys_search_focus = cx.focus_handle();
        let keys_capture_focus = cx.focus_handle();
        let keys_review_focus = cx.focus_handle();
        let actuation_save_focus = cx.focus_handle();
        let actuation_restore_focus = cx.focus_handle();
        let macros_name_focus = cx.focus_handle();
        let macros_steps_focus = cx.focus_handle();
        let macros_record_focus = cx.focus_handle();
        let macros_save_focus = cx.focus_handle();
        let macros_delete_focus = cx.focus_handle();
        let dial_write_focus = cx.focus_handle();
        let oled_write_focus = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let appearance_sub = Some(cx.observe_window_appearance(window, |_this, _win, cx| {
            cx.notify();
        }));
        let reduced_motion = MotionPolicy::from_system().reduced;
        let mut shell = Self {
            store,
            settings,
            settings_error: None,
            daemon,
            battery_cache,
            status: None,
            status_known: false,
            pipe_devices: Vec::new(),
            pipe_reachable: false,
            dismissed_conflicts: HashSet::new(),
            dismissed_build_mismatch: false,
            active_tab: ActiveTab::Desk,
            active_page: RailPage::Lighting,
            desk_cache: DeskCache::new(),
            viewport: Rc::new(RefCell::new(DeskViewport::default())),
            last_frame_at: Instant::now(),
            reduced_motion,
            lighting: LightingViewState::default(),
            studio: StudioViewState::default(),
            looks: LooksViewState::default(),
            keys: None,
            actuation: None,
            macros: None,
            dial_screen: None,
            device_info: None,
            engine_view: EngineViewState::default(),
            focus_handle,
            looks_name_focus,
            looks_prog_focus,
            keys_search_focus,
            keys_capture_focus,
            keys_review_focus,
            actuation_save_focus,
            actuation_restore_focus,
            macros_name_focus,
            macros_steps_focus,
            macros_record_focus,
            macros_save_focus,
            macros_delete_focus,
            macro_record_timer: None,
            dial_write_focus,
            oled_write_focus,
            save_task: None,
            poll_task: None,
            appearance_sub,
            callbacks,
            auto_poll,
        };
        if auto_poll {
            shell.start_polling(cx);
        }
        shell
    }

    pub fn current_theme(&self, window: &Window) -> SwatchTheme {
        SwatchTheme::resolve(self.settings.theme, window.appearance())
    }

    pub fn flush_now(&mut self, cx: &mut Context<Self>) -> Result<(), SaveError> {
        self.save_task = None;
        let res = self.store.flush_now();
        if res.is_err() {
            cx.notify();
        }
        res
    }

    pub fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.store.dirty = true;
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DEBOUNCE).await;
            let _ = this.update(cx, |shell, cx| {
                let _ = shell.store.save_now(false);
                (shell.callbacks.on_tray_sync)(&shell.store, shell.status.as_ref(), cx);
                cx.notify();
            });
        }));
    }

    pub fn start_polling(&mut self, cx: &mut Context<Self>) {
        self.poll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let client = match this.read_with(cx, |s, _| s.daemon.clone()) {
                    Ok(c) => c,
                    Err(_) => break,
                };
                let (status, devs) = cx
                    .background_executor()
                    .spawn(async move {
                        let status = client.read_status_blocking();
                        let devs = client.call_blocking::<Vec<DeviceInfo>>(None, &Command::Devices).ok();
                        (status, devs)
                    })
                    .await;
                let ok = this.update(cx, |shell, cx| {
                    shell.reduced_motion = MotionPolicy::from_system().reduced;
                    shell.status = status;
                    shell.status_known = true;
                    if let Some(d) = devs {
                        shell.pipe_devices = d;
                        shell.pipe_reachable = true;
                    } else {
                        shell.pipe_reachable = false;
                    }
                    // Auto-cancel confirmations if active device disconnected
                    let active_conn = match &shell.active_tab {
                        ActiveTab::Device(id) => shell.is_device_connected(id),
                        _ => true,
                    };
                    if let Some(k) = &mut shell.keys {
                        k.sync_drawer(active_conn);
                    }
                    if let Some(a) = &mut shell.actuation {
                        a.sync_buttons(active_conn);
                    }
                    if let Some(m) = &mut shell.macros {
                        if !active_conn {
                            m.stop_recording();
                            shell.macro_record_timer = None;
                        }
                        m.sync_buttons(active_conn);
                    }
                    if let Some(ds) = &mut shell.dial_screen {
                        ds.sync_buttons(active_conn);
                    }
                    (shell.callbacks.on_tray_sync)(&shell.store, shell.status.as_ref(), cx);
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        }));
    }

    pub fn poll_once(&mut self, cx: &mut Context<Self>) {
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let (status, devs) = cx
                .background_executor()
                .spawn(async move {
                    let status = client.read_status_blocking();
                    let devs = client.call_blocking::<Vec<DeviceInfo>>(None, &Command::Devices).ok();
                    (status, devs)
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.status = status;
                shell.status_known = true;
                if let Some(d) = devs {
                    shell.pipe_devices = d;
                    shell.pipe_reachable = true;
                } else {
                    shell.pipe_reachable = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn is_device_connected(&self, id: &str) -> bool {
        self.status.as_ref().is_some_and(|s| s.devices.iter().any(|d| d.id == id))
            || self.pipe_devices.iter().any(|d| d.id == id)
    }

    pub fn connected_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = if let Some(s) = &self.status {
            s.devices.iter().map(|d| d.id.clone()).collect()
        } else {
            self.pipe_devices.iter().map(|d| d.id.clone()).collect()
        };
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn device_info_for(&self, id: &str) -> Option<&DeviceInfo> {
        self.pipe_devices.iter().find(|d| d.id == id)
    }

    pub fn select_tab(&mut self, tab: ActiveTab, cx: &mut Context<Self>) {
        if self.active_tab == tab {
            return;
        }
        if let Some(k) = &mut self.keys {
            k.disarm_capture();
        }
        if let Some(m) = &mut self.macros {
            m.stop_recording();
            self.macro_record_timer = None;
        }
        self.active_tab = tab.clone();
        match tab {
            ActiveTab::Desk => self.active_page = RailPage::Lighting,
            ActiveTab::Settings => self.active_page = RailPage::AppSettings,
            ActiveTab::Device(id) => {
                let feats = self.device_info_for(&id).map(|i| i.features.as_slice()).unwrap_or(&[]);
                if feats.contains(&Feature::Keymap) {
                    self.active_page = RailPage::Keys;
                    self.load_keys_for(id, cx);
                } else if feats.contains(&Feature::Actuation) {
                    self.active_page = RailPage::Actuation;
                    self.load_actuation_for(id, None, cx);
                } else if feats.contains(&Feature::Macros) {
                    self.active_page = RailPage::Macros;
                    self.load_macros_for(id, cx);
                } else if feats.contains(&Feature::Dial) || feats.contains(&Feature::Oled) {
                    self.active_page = RailPage::DialScreen;
                    self.load_dial_screen_for(id, cx);
                } else {
                    self.active_page = RailPage::DeviceInfo;
                    self.load_device_info_for(id, cx);
                }
            }
        }
        cx.notify();
    }

    pub fn select_page(&mut self, page: RailPage, cx: &mut Context<Self>) {
        if let Some(k) = &mut self.keys {
            k.disarm_capture();
        }
        if let Some(m) = &mut self.macros {
            m.stop_recording();
            self.macro_record_timer = None;
        }
        self.active_page = page;
        if page == RailPage::Looks && !cfg!(target_os = "macos") {
            self.refresh_running_programs(cx);
        }
        if let ActiveTab::Device(id) = self.active_tab.clone() {
            match page {
                RailPage::Keys => self.load_keys_for(id, cx),
                RailPage::Actuation => self.load_actuation_for(id, None, cx),
                RailPage::Macros => self.load_macros_for(id, cx),
                RailPage::DialScreen => self.load_dial_screen_for(id, cx),
                RailPage::DeviceInfo => self.load_device_info_for(id, cx),
                _ => {}
            }
        }
        cx.notify();
    }

    /// Device tabs in exact visual order: `pipe_devices` first, then any extra `status.devices`.
    pub fn ordered_device_tabs(&self) -> Vec<(String, String, bool)> {
        let mut v = Vec::new();
        for info in &self.pipe_devices {
            v.push((info.id.clone(), short_name(&info.name).to_string(), info.support == Support::Experimental));
        }
        if let Some(st) = &self.status {
            for d in &st.devices {
                if !v.iter().any(|(id, _, _)| id == &d.id) {
                    v.push((d.id.clone(), short_name(&d.name).to_string(), false));
                }
            }
        }
        v
    }

    pub fn ordered_device_ids(&self) -> Vec<String> {
        self.ordered_device_tabs().into_iter().map(|(id, _, _)| id).collect()
    }

    pub fn select_tab_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx == 0 {
            self.select_tab(ActiveTab::Desk, cx);
            return;
        }
        let ids = self.ordered_device_ids();
        if let Some(id) = ids.get(idx - 1) {
            self.select_tab(ActiveTab::Device(id.clone()), cx);
        }
    }

    pub fn load_keys_for(&mut self, id: String, cx: &mut Context<Self>) {
        let mut st = KeysViewState::for_device(id.clone());
        st.loading = true;
        self.keys = Some(st);
        let req_id = id.clone();
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let caps =
                        client.call_blocking::<Capabilities>(Some(&id), &Command::Capabilities(Default::default()))?;
                    let profiles = if caps.features.contains(&Feature::Profiles) {
                        client.call_blocking::<ProfileInfo>(Some(&id), &Command::ProfileList).ok()
                    } else {
                        None
                    };
                    let chosen_profile = profiles
                        .as_ref()
                        .and_then(|p| {
                            if let Some(a) = p.active
                                && p.ids.contains(&a)
                            {
                                Some(a)
                            } else if p.ids.len() == 1 {
                                Some(p.ids[0])
                            } else {
                                None
                            }
                        })
                        .or_else(|| if profiles.is_none() { Some(1) } else { None });
                    let (normal, fn_map) = if let Some(prof) = chosen_profile {
                        let n = client
                            .call_blocking::<Vec<KeyMapping>>(
                                Some(&id),
                                &Command::KeymapDump(LayerArgs { layer: Layer::Normal, profile: prof }),
                            )
                            .unwrap_or_default();
                        let h = if caps.keymap_layers.contains(&Layer::Hypershift) {
                            client
                                .call_blocking::<Vec<KeyMapping>>(
                                    Some(&id),
                                    &Command::KeymapDump(LayerArgs { layer: Layer::Hypershift, profile: prof }),
                                )
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        (n, h)
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    let macros = if caps.features.contains(&Feature::Macros) {
                        client
                            .call_blocking::<MacroList>(Some(&id), &Command::MacroList)
                            .map(|l| l.macros)
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    Ok::<_, daemon::DaemonFailure>((caps, profiles, normal, fn_map, macros))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.is_device_connected(&req_id);
                if let Some(k) = &mut shell.keys
                    && k.device_id == req_id
                {
                    k.loading = false;
                    match res {
                        Ok((caps, profiles, normal, fn_map, macros)) => {
                            k.caps = Some(caps);
                            if let Some(p) = profiles {
                                k.apply_profile_list(p);
                            } else {
                                k.selected_profile = Some(1);
                                k.profile_needed = false;
                            }
                            k.normal_map = normal.into_iter().map(|m| (m.name.clone(), m)).collect();
                            k.fn_map = fn_map.into_iter().map(|m| (m.name.clone(), m)).collect();
                            k.macros = macros;
                            k.sync_draft_for_selected();
                            k.error = None;
                        }
                        Err(e) => k.error = Some(e.message),
                    }
                    k.sync_drawer(conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reload_keymap_layer(&mut self, id: String, profile: u8, cx: &mut Context<Self>) {
        let req_id = id.clone();
        let client = self.daemon.clone();
        if let Some(k) = &mut self.keys {
            k.loading = true;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let n = client.call_blocking::<Vec<KeyMapping>>(
                        Some(&id),
                        &Command::KeymapDump(LayerArgs { layer: Layer::Normal, profile }),
                    )?;
                    let h = client
                        .call_blocking::<Vec<KeyMapping>>(
                            Some(&id),
                            &Command::KeymapDump(LayerArgs { layer: Layer::Hypershift, profile }),
                        )
                        .unwrap_or_default();
                    Ok::<_, daemon::DaemonFailure>((n, h))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.is_device_connected(&req_id);
                if let Some(k) = &mut shell.keys
                    && k.device_id == req_id
                    && k.selected_profile == Some(profile)
                {
                    k.loading = false;
                    match res {
                        Ok((n, h)) => {
                            k.normal_map = n.into_iter().map(|m| (m.name.clone(), m)).collect();
                            k.fn_map = h.into_iter().map(|m| (m.name.clone(), m)).collect();
                            k.error = None;
                        }
                        Err(e) => k.error = Some(e.message),
                    }
                    k.sync_drawer(conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_dial_screen_for(&mut self, id: String, cx: &mut Context<Self>) {
        self.dial_screen = Some(DialScreenViewState::for_device(id.clone()));
        let req_id = id.clone();
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let caps =
                        client.call_blocking::<Capabilities>(Some(&id), &Command::Capabilities(Default::default()))?;
                    let profiles = if caps.features.contains(&Feature::Profiles) {
                        client.call_blocking::<ProfileInfo>(Some(&id), &Command::ProfileList).ok()
                    } else {
                        None
                    };
                    let prof = profiles
                        .as_ref()
                        .and_then(|p| {
                            if let Some(a) = p.active
                                && p.ids.contains(&a)
                            {
                                Some(a)
                            } else if p.ids.len() == 1 {
                                Some(p.ids[0])
                            } else {
                                None
                            }
                        })
                        .or_else(|| if profiles.is_none() { Some(1) } else { None });
                    let dial = if caps.features.contains(&Feature::Dial)
                        && let Some(p) = prof
                    {
                        client.call_blocking::<DialState>(Some(&id), &Command::DialGet(ProfileArgs { profile: p })).ok()
                    } else {
                        None
                    };
                    let oled = if caps.features.contains(&Feature::Oled) {
                        client.call_blocking::<OledState>(Some(&id), &Command::OledGet).ok()
                    } else {
                        None
                    };
                    Ok::<_, daemon::DaemonFailure>((caps, profiles, prof, dial, oled))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.is_device_connected(&req_id);
                if let Some(ds) = &mut shell.dial_screen
                    && ds.device_id == req_id
                {
                    match res {
                        Ok((caps, profiles, prof, dial, oled)) => {
                            ds.caps = Some(caps);
                            ds.profile_needed = profiles.as_ref().is_some_and(|p| p.ids.len() > 1 && prof.is_none());
                            ds.profiles = profiles;
                            ds.selected_profile = prof;
                            ds.dial_choice = dial.as_ref().and_then(|d| d.mode);
                            ds.dial = dial;
                            if let Some(b) = oled.as_ref().and_then(|o| o.brightness) {
                                ds.oled_brightness = b;
                            }
                            ds.oled = oled;
                            ds.error = None;
                        }
                        Err(e) => ds.error = Some(e.message),
                    }
                    ds.sync_buttons(conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_device_info_for(&mut self, id: String, cx: &mut Context<Self>) {
        let mut st = DeviceInfoViewState::for_device(id.clone());
        st.info = self.device_info_for(&id).cloned();
        self.device_info = Some(st);
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let caps = client
                        .call_blocking::<Capabilities>(Some(&id), &Command::Capabilities(Default::default()))
                        .ok();
                    let details = client.call_blocking::<DeviceDetails>(Some(&id), &Command::InfoGet).ok();
                    let profiles = client.call_blocking::<ProfileInfo>(Some(&id), &Command::ProfileList).ok();
                    (id, caps, details, profiles)
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(di) = &mut shell.device_info
                    && di.device_id == res.0
                {
                    di.caps = res.1;
                    di.details = res.2;
                    di.profiles = res.3;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn handle_lighting_action(&mut self, action: LightingAction, cx: &mut Context<Self>) {
        if matches!(action, LightingAction::OpenStudio) {
            self.active_page = RailPage::Studio;
            cx.notify();
            return;
        }
        if matches!(action, LightingAction::Undo) {
            if self.store.undo() {
                self.schedule_save(cx);
                cx.notify();
            }
            return;
        }
        if matches!(action, LightingAction::Redo) {
            if self.store.redo() {
                self.schedule_save(cx);
                cx.notify();
            }
            return;
        }
        let connected = self.connected_ids();
        let external = self.status.as_ref().map(|s| s.openrgb.devices.as_slice()).unwrap_or(&[]);
        let desk = self.desk_cache.get(&connected, external, &self.store.config.desk);
        let mut vp = self.viewport.borrow_mut();
        let mut record_key = None;
        let mut should_record = false;
        let mut record = |k: Option<&'static str>| {
            should_record = true;
            record_key = k;
        };
        let dirty = {
            let store = &mut self.store;
            let dev_name = |id: &str| {
                desk.devices
                    .iter()
                    .find(|(_, d)| d.id == id)
                    .map(|(_, d)| short_name(&d.name).to_string())
                    .unwrap_or_else(|| id.to_string())
            };
            match &action {
                LightingAction::SelectEffectKind(_)
                | LightingAction::UpdateEffect(_, _)
                | LightingAction::DropZone(_)
                | LightingAction::SetBrightness(_)
                | LightingAction::SetSaturation(_)
                | LightingAction::SetWheelCenter(_)
                | LightingAction::PickLight(_, _, _)
                | LightingAction::MarqueeLights(_, _)
                | LightingAction::ArrangeMove(_, _, _, _) => {
                    let key = match &action {
                        LightingAction::UpdateEffect(_, k) => *k,
                        LightingAction::SetBrightness(_) => Some("brightness"),
                        LightingAction::SetSaturation(_) => Some("saturation"),
                        LightingAction::SetWheelCenter(_) => Some("wheel-center"),
                        LightingAction::PickLight(_, _, _) => Some("pick-light"),
                        _ => None,
                    };
                    store.record_change(key, Instant::now());
                }
                LightingAction::ResetArrangement if !store.config.desk.is_empty() => {
                    store.record_change(None, Instant::now());
                }
                _ => {}
            }
            apply_lighting_action(&mut self.lighting, &mut store.config, &desk, &mut vp, action, dev_name, &mut record)
        };
        drop(vp);
        let _ = should_record;
        let _ = record_key;
        if dirty {
            self.schedule_save(cx);
        }
        cx.notify();
    }

    pub fn handle_studio_action(&mut self, action: StudioAction, cx: &mut Context<Self>) {
        if matches!(action, StudioAction::Undo) {
            if self.store.undo() {
                self.schedule_save(cx);
                cx.notify();
            }
            return;
        }
        if matches!(action, StudioAction::Redo) {
            if self.store.redo() {
                self.schedule_save(cx);
                cx.notify();
            }
            return;
        }
        let connected = self.connected_ids();
        let external = self.status.as_ref().map(|s| s.openrgb.devices.as_slice()).unwrap_or(&[]);
        let desk = self.desk_cache.get(&connected, external, &self.store.config.desk);
        let mut vp = self.viewport.borrow_mut();
        match &action {
            StudioAction::AddLayer
            | StudioAction::AddLayerKind(_, _)
            | StudioAction::DuplicateLayer(_)
            | StudioAction::MoveUp(_)
            | StudioAction::MoveDown(_)
            | StudioAction::DeleteLayer(_)
            | StudioAction::ToggleEnabled(_)
            | StudioAction::SetMaskKind(_)
            | StudioAction::ToggleDeviceInMask(_)
            | StudioAction::ApplyPreset(_)
            | StudioAction::InvertLights
            | StudioAction::ClearLights
            | StudioAction::SetEffectKind(_) => {
                self.store.record_change(None, Instant::now());
            }
            StudioAction::SetOpacity(_) => self.store.record_change(Some("studio-opacity"), Instant::now()),
            StudioAction::UpdateLayerEffect(_) => self.store.record_change(Some("studio-fx"), Instant::now()),
            StudioAction::Preview(LightingAction::PickLight(_, _, _)) => {
                self.store.record_change(Some("studio-pick"), Instant::now());
            }
            StudioAction::Preview(LightingAction::MarqueeLights(_, _))
            | StudioAction::Preview(LightingAction::ArrangeMove(_, _, _, _)) => {
                self.store.record_change(None, Instant::now());
            }
            StudioAction::Preview(LightingAction::ResetArrangement) if !self.store.config.desk.is_empty() => {
                self.store.record_change(None, Instant::now());
            }
            StudioAction::Preview(LightingAction::SetWheelCenter(_)) => {
                self.store.record_change(Some("studio-wheel"), Instant::now());
            }
            _ => {}
        }
        let dirty = apply_studio_action(&mut self.studio, &mut self.store.config, &desk, &mut vp, action, |_| {});
        drop(vp);
        if dirty {
            self.schedule_save(cx);
        }
        cx.notify();
    }

    pub fn handle_keys_action(&mut self, action: KeysAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.keys.as_ref().map(|k| k.device_id.clone()) else { return };
        let conn = self.is_device_connected(&id);
        let dname =
            self.device_info_for(&id).map(|i| short_name(&i.name).to_string()).unwrap_or_else(|| "device".into());
        let Some(k) = &mut self.keys else { return };

        match action {
            KeysAction::SelectProfile(p) => {
                k.selected_profile = Some(p);
                k.profile_needed = false;
                k.staged.clear();
                k.results = None;
                k.disarm_capture();
                k.sync_drawer(conn);
                self.reload_keymap_layer(id, p, cx);
            }
            KeysAction::SelectLayer(layer) => {
                if k.layer != layer {
                    k.layer = layer;
                    k.staged.clear();
                    k.results = None;
                    k.disarm_capture();
                    k.sync_draft_for_selected();
                    k.sync_drawer(conn);
                }
            }
            KeysAction::SelectKey(name) => {
                let mapped = k
                    .caps
                    .as_ref()
                    .and_then(|c| c.keys.iter().find(|ki| ki.led.as_deref() == Some(name.as_str()) || ki.name == name))
                    .map(|ki| ki.name.clone())
                    .unwrap_or(name);
                k.selected_key = Some(mapped);
                k.disarm_capture();
                k.sync_draft_for_selected();
            }
            KeysAction::FocusKey(name) => {
                k.focused_key = Some(name);
            }
            KeysAction::SearchKey(q) => {
                k.search = q;
            }
            KeysAction::ToggleModifier { key_name, mod_spec } => {
                let mut mods: Vec<&str> = k.draft_mods.iter().map(String::as_str).collect();
                let spec_ref = mod_spec.as_str();
                if mods.contains(&spec_ref) {
                    mods.retain(|x| *x != spec_ref);
                } else {
                    mods.push(spec_ref);
                }
                let next_mods = order_modifiers(&mods);
                if let Some(spec) = format_key_spec(&next_mods, k.draft_usage.as_deref())
                    && let Ok(parsed) = Function::parse_spec(&spec)
                    && let Some(before_desc) = k.active_map().get(&key_name).map(|m| m.description.clone())
                {
                    let desc = parsed.describe();
                    k.draft_mods = next_mods;
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc,
                            after_spec: spec,
                            after_desc: desc,
                            kind: StagedWriteKind::Set,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                }
            }
            KeysAction::ToggleCapture => {
                if k.capturing {
                    k.disarm_capture();
                } else {
                    k.capturing = true;
                    k.capture_error = None;
                    window.focus(&self.keys_capture_focus, cx);
                }
            }
            KeysAction::CancelCapture => {
                k.disarm_capture();
            }
            KeysAction::CaptureKeyDown { key_name, keystroke } => {
                if let Some((mods, usage)) = capture_gpui_keystroke(&keystroke)
                    && let Some(spec) = format_key_spec(&mods, Some(&usage))
                    && let Ok(parsed) = Function::parse_spec(&spec)
                    && let Some(before_desc) = k.active_map().get(&key_name).map(|m| m.description.clone())
                {
                    k.draft_mods = mods;
                    k.draft_usage = Some(usage);
                    k.disarm_capture();
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc,
                            after_spec: spec,
                            after_desc: parsed.describe(),
                            kind: StagedWriteKind::Set,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                } else if !matches!(keystroke.key.as_str(), "control" | "shift" | "alt" | "platform" | "function") {
                    k.capture_error = Some(format!("“{}” isn't supported for shortcut capture.", keystroke.key));
                }
            }
            KeysAction::CaptureKeyUp { key_name, keystroke } => {
                if let Some((mods, usage)) = capture_gpui_keystroke(&keystroke)
                    && let Some(spec) = format_key_spec(&mods, Some(&usage))
                    && let Ok(parsed) = Function::parse_spec(&spec)
                    && let Some(before_desc) = k.active_map().get(&key_name).map(|m| m.description.clone())
                {
                    k.draft_mods = mods;
                    k.draft_usage = Some(usage);
                    k.disarm_capture();
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc,
                            after_spec: spec,
                            after_desc: parsed.describe(),
                            kind: StagedWriteKind::Set,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                }
            }
            KeysAction::SetMacroMode { key_name, macro_id, mode, times } => {
                let spec = format_macro_spec(mode, macro_id, times);
                if let Some(before_desc) = k.active_map().get(&key_name).map(|m| m.description.clone()) {
                    let desc = action_name_with_macros(&spec, &spec, &id, &k.macros);
                    k.macro_mode = mode;
                    k.macro_times = times.max(1);
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc,
                            after_spec: spec,
                            after_desc: desc,
                            kind: StagedWriteKind::Set,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                }
            }
            KeysAction::StageSet { key_name, spec, label } => {
                if let Some(m) = k.active_map().get(&key_name) {
                    let before_desc = m.description.clone();
                    if let Some((mods, usage)) = parse_key_mods_and_usage(&spec) {
                        k.draft_mods = mods;
                        k.draft_usage = usage;
                    } else {
                        k.draft_mods.clear();
                        k.draft_usage = None;
                    }
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc,
                            after_spec: spec,
                            after_desc: label,
                            kind: StagedWriteKind::Set,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                }
            }
            KeysAction::StageReset { key_name } => {
                if let Some(m) = k.active_map().get(&key_name) {
                    k.staged.insert(
                        key_name.clone(),
                        PendingKeyEdit {
                            key_name,
                            before_desc: m.description.clone(),
                            after_spec: String::new(),
                            after_desc: "Original".into(),
                            kind: StagedWriteKind::Reset,
                        },
                    );
                    k.results = None;
                    k.sync_drawer(conn);
                }
            }
            KeysAction::RemoveStaged(key_name) => {
                k.staged.remove(&key_name);
                k.sync_drawer(conn);
            }
            KeysAction::DiscardAll => {
                k.staged.clear();
                k.drawer.cancel();
            }
            KeysAction::OpenReview => {
                let locked = crate::components::check_notice::feature_locked(k.caps.as_ref(), Feature::Keymap);
                let dis = !conn || locked || k.selected_profile.is_none();
                let items = k.staged_items();
                let snap = k.snapshot_key(conn);
                let warn = format!(
                    "Saved in {dname}'s onboard memory and keeps working without uncoil. Use Restore original to undo."
                );
                k.drawer.open_review(&dname, k.selected_profile, k.layer.as_str(), &items, &warn, &snap, dis, k.saving);
            }
            KeysAction::CancelReview => {
                k.drawer.cancel();
                let _ = window;
            }
            KeysAction::DismissResults => {
                k.results = None;
            }
            KeysAction::Reload => {
                if let Some(p) = k.selected_profile {
                    self.reload_keymap_layer(id, p, cx);
                } else {
                    self.load_keys_for(id, cx);
                }
            }
            KeysAction::RunCheck => {
                k.checking = true;
                k.error = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { client.call_blocking::<Vec<FeatureCheck>>(Some(&id), &Command::CheckRun) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(k) = &mut shell.keys
                            && k.device_id == req_id
                        {
                            k.checking = false;
                            match res {
                                Ok(checks) => {
                                    if let Some(c) = &mut k.caps {
                                        c.checks = checks;
                                    }
                                    k.error = None;
                                }
                                Err(e) => k.error = Some(e.message),
                            }
                            k.sync_drawer(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            KeysAction::ConfirmSave => {
                let locked = crate::components::check_notice::feature_locked(k.caps.as_ref(), Feature::Keymap);
                let dis = !conn || locked || k.selected_profile.is_none();
                let snap = k.snapshot_key(conn);
                let Some(frozen_items) = k.drawer.confirm(dis, k.saving, k.staged.is_empty(), &snap) else {
                    cx.notify();
                    return;
                };
                let Some(profile) = k.selected_profile else { return };
                let layer = k.layer;
                let edits: Vec<PendingKeyEdit> =
                    frozen_items.iter().filter_map(|it| k.staged.get(&it.id).cloned()).collect();
                k.saving = true;
                k.results = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let (outcomes, refresh) = cx
                        .background_executor()
                        .spawn(async move {
                            let mut out = Vec::new();
                            let mut aborted = false;
                            for e in edits {
                                if aborted {
                                    out.push(StagedWriteOutcome {
                                        id: e.key_name.clone(),
                                        label: e.key_name,
                                        status: StagedWriteStatus::Skipped,
                                        detail: "Skipped after an earlier write failed.".into(),
                                    });
                                    continue;
                                }
                                let cmd = match e.kind {
                                    StagedWriteKind::Set => match Function::parse_spec(&e.after_spec) {
                                        Ok(function) => Command::KeymapSet(KeySetArgs {
                                            key: e.key_name.clone(),
                                            layer,
                                            profile,
                                            function,
                                            write: true,
                                        }),
                                        Err(err) => {
                                            out.push(StagedWriteOutcome {
                                                id: e.key_name.clone(),
                                                label: e.key_name,
                                                status: StagedWriteStatus::Failed,
                                                detail: format!("{err}"),
                                            });
                                            aborted = true;
                                            continue;
                                        }
                                    },
                                    StagedWriteKind::Reset => Command::KeymapReset(KeyResetArgs {
                                        key: e.key_name.clone(),
                                        layer,
                                        profile,
                                        write: true,
                                    }),
                                };
                                match client.call_blocking::<WriteResult<KeyMapping>>(Some(&id), &cmd) {
                                    Ok(wr) => {
                                        let status = if wr.unchanged {
                                            StagedWriteStatus::Unchanged
                                        } else if wr.verified {
                                            StagedWriteStatus::Verified
                                        } else {
                                            StagedWriteStatus::Mismatch
                                        };
                                        let detail = if wr.unchanged {
                                            format!("Already {}", wr.after.description)
                                        } else {
                                            format!("Read back: {}", wr.after.description)
                                        };
                                        out.push(StagedWriteOutcome {
                                            id: e.key_name.clone(),
                                            label: e.key_name,
                                            status,
                                            detail,
                                        });
                                    }
                                    Err(err) => {
                                        out.push(StagedWriteOutcome {
                                            id: e.key_name.clone(),
                                            label: e.key_name,
                                            status: StagedWriteStatus::Failed,
                                            detail: err.message,
                                        });
                                        if err.code.is_some() || err.unreachable {
                                            aborted = true;
                                        }
                                    }
                                }
                            }
                            let dump = client
                                .call_blocking::<Vec<KeyMapping>>(
                                    Some(&id),
                                    &Command::KeymapDump(LayerArgs { layer, profile }),
                                )
                                .ok();
                            (out, dump)
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(k) = &mut shell.keys
                            && k.device_id == req_id
                        {
                            k.saving = false;
                            if k.selected_profile == Some(profile) && k.layer == layer {
                                for o in &outcomes {
                                    if matches!(o.status, StagedWriteStatus::Verified | StagedWriteStatus::Unchanged) {
                                        k.staged.remove(&o.id);
                                    }
                                }
                            }
                            if k.selected_profile == Some(profile)
                                && let Some(dump) = refresh
                            {
                                let target = match layer {
                                    Layer::Normal => &mut k.normal_map,
                                    Layer::Hypershift => &mut k.fn_map,
                                };
                                *target = dump.into_iter().map(|m| (m.name.clone(), m)).collect();
                            }
                            k.results = Some(outcomes);
                            k.sync_drawer(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn refresh_running_programs(&mut self, cx: &mut Context<Self>) {
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { client.call_blocking::<Vec<Program>>(None, &Command::Programs) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if let Ok(list) = res {
                    shell.looks.running_programs = list;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn handle_looks_action(&mut self, action: LooksAction, cx: &mut Context<Self>) {
        match action {
            LooksAction::Apply(name) => {
                self.looks.outcome = None;
                if apply_look(&mut self.looks, &mut self.store.config, &name) {
                    self.schedule_save(cx);
                }
            }
            LooksAction::ToggleDetails(name) => {
                self.looks.outcome = None;
                if self.looks.open_name.as_deref() == Some(name.as_str()) {
                    self.looks.open_name = None;
                    self.looks.rename_draft.clear();
                } else {
                    self.looks.open_name = Some(name.clone());
                    self.looks.rename_draft = name;
                    if !cfg!(target_os = "macos") {
                        self.refresh_running_programs(cx);
                    }
                }
            }
            LooksAction::SaveCurrent => {
                self.looks.outcome = None;
                let created = save_current_look(&mut self.looks, &mut self.store.config);
                self.looks.outcome = Some((format!("Saved “{created}”."), false));
                self.schedule_save(cx);
            }
            LooksAction::RenameDraft(s) => {
                self.looks.rename_draft = s;
            }
            LooksAction::CommitRename => {
                if let Some(old) = self.looks.open_name.clone() {
                    let wanted = self.looks.rename_draft.clone();
                    if rename_look(&mut self.looks, &mut self.store.config, &old, &wanted) {
                        self.schedule_save(cx);
                    }
                }
            }
            LooksAction::Replace(name) => {
                if replace_look(&mut self.looks, &mut self.store.config, &name) {
                    self.schedule_save(cx);
                }
            }
            LooksAction::Delete(name) => {
                if delete_look(&mut self.looks, &mut self.store.config, &name) {
                    self.schedule_save(cx);
                }
            }
            LooksAction::Undo => {
                if undo_look_change(&mut self.looks, &mut self.store.config) {
                    self.schedule_save(cx);
                }
            }
            LooksAction::RefreshPrograms => self.refresh_running_programs(cx),
            LooksAction::ProgramDraft(p) => {
                self.looks.program_draft = p;
            }
            LooksAction::AddProgram(p) => {
                if let Some(open) = self.looks.open_name.clone()
                    && add_program(&mut self.looks, &mut self.store.config, &open, &p)
                {
                    self.schedule_save(cx);
                }
            }
            LooksAction::RemoveProgram(p) => {
                if let Some(open) = self.looks.open_name.clone()
                    && remove_program(&mut self.looks, &mut self.store.config, &open, &p)
                {
                    self.schedule_save(cx);
                }
            }
            LooksAction::ImportPrompt => {
                let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open look file".into()),
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(paths))) = rx.await else { return };
                    let Some(path) = paths.into_iter().next() else { return };
                    let parsed = cx
                        .background_executor()
                        .spawn(async move {
                            let meta = std::fs::metadata(&path).map_err(|e| format!("Could not read file: {e}"))?;
                            if meta.len() > uncoil_core::look::MAX_FILE as u64 {
                                return Err("This file isn't an uncoil look.".to_string());
                            }
                            let text =
                                std::fs::read_to_string(&path).map_err(|e| format!("Could not read file: {e}"))?;
                            Look::from_file(&text)
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        match parsed {
                            Ok(look) => {
                                let name = import_look(&mut shell.looks, &mut shell.store.config, look);
                                shell.looks.outcome =
                                    Some((format!("Added “{name}”. Click it to put it on your desk."), false));
                                shell.schedule_save(cx);
                            }
                            Err(e) => shell.looks.outcome = Some((e, true)),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            LooksAction::Export(name) => {
                let Some(look) = self.store.config.looks.iter().find(|l| l.name == name).cloned() else { return };
                let dir = std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(std::env::temp_dir);
                let suggested = look.file_name();
                let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(dest))) = rx.await else { return };
                    let json = look.to_file();
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            std::fs::write(&dest, json)
                                .map(|()| dest.file_name().and_then(|n| n.to_str()).unwrap_or("look.json").to_string())
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        shell.looks.outcome = match res {
                            Ok(fname) => Some((format!("Saved “{fname}”."), false)),
                            Err(e) => Some((format!("Could not save look: {e}"), true)),
                        };
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub fn load_actuation_for(&mut self, id: String, profile: Option<u8>, cx: &mut Context<Self>) {
        let mut st = self
            .actuation
            .take()
            .filter(|a| a.device_id == id)
            .unwrap_or_else(|| ActuationViewState::for_device(id.clone()));
        st.loading = true;
        st.error = None;
        self.actuation = Some(st);
        let req_id = id.clone();
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let caps =
                        client.call_blocking::<Capabilities>(Some(&id), &Command::Capabilities(Default::default()))?;
                    let dump = client.call_blocking::<ActuationDump>(
                        Some(&id),
                        &Command::ActuationDump(ActuationDumpArgs { profile }),
                    )?;
                    Ok::<_, daemon::DaemonFailure>((caps, dump))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.is_device_connected(&req_id);
                if let Some(a) = &mut shell.actuation
                    && a.device_id == req_id
                {
                    a.loading = false;
                    match res {
                        Ok((caps, dump)) => {
                            a.caps = Some(caps);
                            a.selected_profile = Some(dump.profile);
                            let valid: std::collections::BTreeSet<u8> = dump.keys.iter().map(|k| k.key).collect();
                            a.selected_ids.retain(|k| valid.contains(k));
                            a.dump = Some(dump);
                            a.sync_draft_from_target();
                            a.error = None;
                        }
                        Err(e) => a.error = Some(e.message),
                    }
                    a.sync_buttons(conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn handle_actuation_action(&mut self, action: ActuationAction, cx: &mut Context<Self>) {
        let Some(id) = self.actuation.as_ref().map(|a| a.device_id.clone()) else { return };
        let conn = self.is_device_connected(&id);
        let Some(a) = &mut self.actuation else { return };

        match action {
            ActuationAction::Reload => {
                let prof = a.selected_profile;
                self.load_actuation_for(id, prof, cx);
            }
            ActuationAction::SelectProfile(p) => {
                a.selected_profile = Some(p);
                a.outcome = None;
                a.picked = false;
                a.sync_buttons(conn);
                self.load_actuation_for(id, Some(p), cx);
            }
            ActuationAction::SetScope(scope) => {
                a.scope = scope;
                a.outcome = None;
                a.sync_draft_from_target();
                a.sync_buttons(conn);
            }
            ActuationAction::ToggleKeyShape(shape) => {
                if let Some(kid) = a
                    .dump
                    .as_ref()
                    .and_then(|d| d.keys.iter().find(|k| k.led.as_deref() == Some(shape.as_str())))
                    .map(|k| k.key)
                {
                    if a.scope != ActuationScope::PerKey {
                        a.scope = ActuationScope::PerKey;
                        a.selected_ids.clear();
                        a.selected_ids.insert(kid);
                    } else if !a.selected_ids.insert(kid) {
                        a.selected_ids.remove(&kid);
                    }
                    a.outcome = None;
                    a.sync_draft_from_target();
                    a.sync_buttons(conn);
                }
            }
            ActuationAction::SelectOutlier(kid) => {
                a.scope = ActuationScope::PerKey;
                a.selected_ids.clear();
                a.selected_ids.insert(kid);
                a.outcome = None;
                a.sync_draft_from_target();
                a.sync_buttons(conn);
            }
            ActuationAction::SetDraftTenths(t) => {
                let lo = a.min_tenths();
                let hi = a.max_tenths();
                a.draft_tenths = t.clamp(lo, hi);
                a.picked = true;
                a.sync_buttons(conn);
            }
            ActuationAction::OpenSave => {
                let locked = crate::components::check_notice::feature_locked(a.caps.as_ref(), Feature::Actuation);
                let dis = !conn || locked || a.dump.is_none();
                let snap = a.snapshot_key(conn);
                let p = a.dump.as_ref().map(|d| d.profile).or(a.selected_profile).unwrap_or(1);
                a.save_btn.open(
                    dis,
                    a.busy,
                    Some(format!("Profile {p} · {}", format_tenths_mm(a.draft_tenths))),
                    "Writes to onboard keyboard memory with read-back verification.".into(),
                    Some(snap),
                );
            }
            ActuationAction::CancelSave => {
                a.save_btn.cancel();
            }
            ActuationAction::OpenRestore => {
                let locked = crate::components::check_notice::feature_locked(a.caps.as_ref(), Feature::Actuation);
                let dis = !conn || locked || a.dump.is_none() || a.restorable_count() == 0;
                let snap = a.snapshot_key(conn);
                let p = a.dump.as_ref().map(|d| d.profile).or(a.selected_profile).unwrap_or(1);
                let cnt = a.restorable_count();
                a.restore_btn.open(
                    dis,
                    a.busy,
                    Some(format!("Profile {p} · Restore {cnt} key(s)")),
                    "Restores keys changed by uncoil back to their recorded original values.".into(),
                    Some(snap),
                );
            }
            ActuationAction::CancelRestore => {
                a.restore_btn.cancel();
            }
            ActuationAction::RunCheck => {
                a.checking = true;
                a.error = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { client.call_blocking::<Vec<FeatureCheck>>(Some(&id), &Command::CheckRun) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(a) = &mut shell.actuation
                            && a.device_id == req_id
                        {
                            a.checking = false;
                            match res {
                                Ok(checks) => {
                                    if let Some(c) = &mut a.caps {
                                        c.checks = checks;
                                    }
                                    a.error = None;
                                }
                                Err(e) => a.error = Some(e.message),
                            }
                            a.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            ActuationAction::ConfirmSave | ActuationAction::ConfirmRestore => {
                let is_restore = matches!(action, ActuationAction::ConfirmRestore);
                let locked = crate::components::check_notice::feature_locked(a.caps.as_ref(), Feature::Actuation);
                let dis = !conn || locked || a.dump.is_none() || (is_restore && a.restorable_count() == 0);
                let snap = a.snapshot_key(conn);
                let ok = if is_restore {
                    a.restore_btn.confirm(dis, a.busy, Some(&snap))
                } else {
                    a.save_btn.confirm(dis, a.busy, Some(&snap))
                };
                if !ok {
                    cx.notify();
                    return;
                }
                let Some(dump) = a.dump.clone() else { return };
                let profile = dump.profile;
                let all = a.scope == ActuationScope::All;
                let keys: Vec<String> =
                    if all { Vec::new() } else { a.selected_ids.iter().map(|k| format!("#{k}")).collect() };
                let tenths = a.draft_tenths.clamp(a.min_tenths(), a.max_tenths());
                let cmd = if is_restore {
                    Command::ActuationReset(ActuationResetArgs { profile, all, keys, write: true })
                } else {
                    Command::ActuationSet(ActuationSetArgs { profile, all, keys, tenths, write: true })
                };
                a.busy = true;
                a.outcome = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            let wr = client.call_blocking::<ActuationWriteResult>(Some(&id), &cmd)?;
                            let refreshed = client
                                .call_blocking::<ActuationDump>(
                                    Some(&id),
                                    &Command::ActuationDump(ActuationDumpArgs { profile: Some(profile) }),
                                )
                                .ok();
                            Ok::<_, daemon::DaemonFailure>((wr, refreshed))
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(a) = &mut shell.actuation
                            && a.device_id == req_id
                        {
                            a.busy = false;
                            match res {
                                Ok((wr, refreshed)) => {
                                    let msg = if let Some(pe) = &wr.partial_error {
                                        (format!("Partial failure: {pe}"), true)
                                    } else if !wr.verified {
                                        ("Read-back did not match the requested value.".into(), true)
                                    } else if wr.unchanged {
                                        ("Already set to that actuation point.".into(), false)
                                    } else {
                                        (
                                            format!(
                                                "Saved and verified {} key(s) on Profile {}.",
                                                wr.applied_keys.len(),
                                                wr.profile
                                            ),
                                            false,
                                        )
                                    };
                                    a.outcome = Some(msg);
                                    if a.selected_profile == Some(profile)
                                        && let Some(d) = refreshed
                                    {
                                        a.dump = Some(d);
                                        a.sync_draft_from_target();
                                    }
                                }
                                Err(e) => a.outcome = Some((e.message, true)),
                            }
                            a.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub fn load_macros_for(&mut self, id: String, cx: &mut Context<Self>) {
        let mut st =
            self.macros.take().filter(|m| m.device_id == id).unwrap_or_else(|| MacrosViewState::for_device(id.clone()));
        st.loading = true;
        st.error = None;
        self.macros = Some(st);
        let req_id = id.clone();
        let client = self.daemon.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let caps =
                        client.call_blocking::<Capabilities>(Some(&id), &Command::Capabilities(Default::default()))?;
                    let list = client.call_blocking::<MacroList>(Some(&id), &Command::MacroList)?;
                    Ok::<_, daemon::DaemonFailure>((caps, list))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.is_device_connected(&req_id);
                if let Some(m) = &mut shell.macros
                    && m.device_id == req_id
                {
                    m.loading = false;
                    match res {
                        Ok((caps, list)) => {
                            if let Some(k) = &mut shell.keys
                                && k.device_id == req_id
                            {
                                k.macros = list.macros.clone();
                            }
                            m.caps = Some(caps);
                            m.list = Some(list);
                            m.error = None;
                        }
                        Err(e) => m.error = Some(e.message),
                    }
                    m.sync_buttons(conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn arm_macro_record_timeout(&mut self, cx: &mut Context<Self>) {
        self.macro_record_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(RECORD_IDLE_SECS)).await;
            let _ = this.update(cx, |shell, cx| {
                let conn = shell.macros.as_ref().is_some_and(|m| shell.is_device_connected(&m.device_id));
                if let Some(m) = &mut shell.macros
                    && m.recording
                {
                    m.stop_recording();
                    m.sync_buttons(conn);
                    cx.notify();
                }
            });
        }));
    }

    pub fn handle_macros_action(&mut self, action: MacrosAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.macros.as_ref().map(|m| m.device_id.clone()) else { return };
        let conn = self.is_device_connected(&id);
        let Some(m) = &mut self.macros else { return };

        match action {
            MacrosAction::Reload => {
                m.stop_recording();
                self.macro_record_timer = None;
                self.load_macros_for(id, cx);
            }
            MacrosAction::NewMacro => {
                m.load_entry(None);
                m.outcome = None;
                self.macro_record_timer = None;
                m.sync_buttons(conn);
            }
            MacrosAction::PickMacro(mid) => {
                m.stop_recording();
                self.macro_record_timer = None;
                m.busy = true;
                m.outcome = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            client.call_blocking::<MacroEntry>(Some(&id), &Command::MacroGet(MacroArgs { id: mid }))
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(m) = &mut shell.macros
                            && m.device_id == req_id
                        {
                            m.busy = false;
                            match res {
                                Ok(entry) => m.load_entry(Some(entry)),
                                Err(e) => m.outcome = Some((e.message, true)),
                            }
                            m.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            MacrosAction::SetName(n) => {
                m.name = n;
                m.sync_buttons(conn);
            }
            MacrosAction::SetSteps(s) => {
                m.steps = s;
                m.sync_buttons(conn);
            }
            MacrosAction::PasteSteps => {
                if let Some(txt) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    if !m.steps.is_empty() && !m.steps.ends_with('\n') {
                        m.steps.push('\n');
                    }
                    m.steps.push_str(txt.trim_end());
                    m.sync_buttons(conn);
                }
            }
            MacrosAction::ToggleRecording => {
                if m.recording {
                    m.stop_recording();
                    self.macro_record_timer = None;
                    m.sync_buttons(conn);
                } else {
                    m.recording = true;
                    window.focus(&self.macros_record_focus, cx);
                    self.arm_macro_record_timeout(cx);
                }
            }
            MacrosAction::RecordKey { down, key } => {
                if m.recording {
                    let lines = m.recorder.key(down, &key);
                    m.append_lines(&lines);
                    m.sync_buttons(conn);
                    self.arm_macro_record_timeout(cx);
                }
            }
            MacrosAction::StopRecording => {
                m.stop_recording();
                self.macro_record_timer = None;
                m.sync_buttons(conn);
            }
            MacrosAction::OpenSave => {
                let locked = crate::components::check_notice::feature_locked(m.caps.as_ref(), Feature::Macros);
                let dis = !conn || locked || m.list.is_none() || !m.is_dirty();
                let snap = m.snapshot_key(conn);
                let warn = if m.open.is_some() {
                    "Replaces the macro in onboard memory. Old space isn't freed."
                } else {
                    "Saves the macro in onboard memory."
                };
                m.save_btn.open(dis, m.busy, Some(m.name.trim().to_string()), warn.into(), Some(snap));
            }
            MacrosAction::CancelSave => {
                m.save_btn.cancel();
            }
            MacrosAction::OpenDelete => {
                let locked = crate::components::check_notice::feature_locked(m.caps.as_ref(), Feature::Macros);
                let dis = !conn || locked || m.list.is_none() || m.open.is_none();
                let snap = m.snapshot_key(conn);
                let summary = m.open.as_ref().map(|o| format!("Macro {}", o.id));
                m.delete_btn.open(
                    dis,
                    m.busy,
                    summary,
                    "Removes this macro from onboard memory. Cannot be undone here.".into(),
                    Some(snap),
                );
            }
            MacrosAction::CancelDelete => {
                m.delete_btn.cancel();
            }
            MacrosAction::RunCheck => {
                m.checking = true;
                m.error = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { client.call_blocking::<Vec<FeatureCheck>>(Some(&id), &Command::CheckRun) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(m) = &mut shell.macros
                            && m.device_id == req_id
                        {
                            m.checking = false;
                            match res {
                                Ok(checks) => {
                                    if let Some(c) = &mut m.caps {
                                        c.checks = checks;
                                    }
                                    m.error = None;
                                }
                                Err(e) => m.error = Some(e.message),
                            }
                            m.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            MacrosAction::ConfirmSave | MacrosAction::ConfirmDelete => {
                let is_delete = matches!(action, MacrosAction::ConfirmDelete);
                let locked = crate::components::check_notice::feature_locked(m.caps.as_ref(), Feature::Macros);
                let dis =
                    !conn || locked || m.list.is_none() || if is_delete { m.open.is_none() } else { !m.is_dirty() };
                let snap = m.snapshot_key(conn);
                let ok = if is_delete {
                    m.delete_btn.confirm(dis, m.busy, Some(&snap))
                } else {
                    m.save_btn.confirm(dis, m.busy, Some(&snap))
                };
                if !ok {
                    cx.notify();
                    return;
                }
                m.stop_recording();
                self.macro_record_timer = None;
                let cmd = if is_delete {
                    let Some(open) = &m.open else { return };
                    Command::MacroDelete(MacroDeleteArgs { id: open.id, write: true })
                } else if let Some(open) = &m.open {
                    Command::MacroReplace(MacroReplaceArgs {
                        id: open.id,
                        name: Some(m.name.trim().to_string()),
                        steps: m.steps.trim().to_string(),
                        write: true,
                    })
                } else {
                    Command::MacroCreate(MacroCreateArgs {
                        name: m.name.trim().to_string(),
                        steps: m.steps.trim().to_string(),
                        write: true,
                    })
                };
                m.busy = true;
                m.outcome = None;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            let wr = client.call_blocking::<WriteResult<Option<MacroEntry>>>(Some(&id), &cmd);
                            let list = client.call_blocking::<MacroList>(Some(&id), &Command::MacroList).ok();
                            (wr, list)
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(m) = &mut shell.macros
                            && m.device_id == req_id
                        {
                            m.busy = false;
                            if let Some(l) = res.1 {
                                if let Some(k) = &mut shell.keys
                                    && k.device_id == req_id
                                {
                                    k.macros = l.macros.clone();
                                }
                                m.list = Some(l);
                            }
                            match res.0 {
                                Ok(wr) => {
                                    m.load_entry(wr.after);
                                    m.outcome = Some((
                                        if is_delete {
                                            "Deleted and verified.".into()
                                        } else if wr.unchanged {
                                            "Already stored that way.".into()
                                        } else if wr.verified {
                                            "Saved and verified by read-back.".into()
                                        } else {
                                            "Saved, but read-back did not match.".into()
                                        },
                                        !wr.verified && !is_delete,
                                    ));
                                }
                                Err(e) => m.outcome = Some((e.message, true)),
                            }
                            m.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn handle_dial_screen_action(&mut self, action: DialScreenAction, cx: &mut Context<Self>) {
        let Some(id) = self.dial_screen.as_ref().map(|d| d.device_id.clone()) else { return };
        let conn = self.is_device_connected(&id);
        let Some(ds) = &mut self.dial_screen else { return };

        match action {
            DialScreenAction::SelectProfile(p) => {
                ds.selected_profile = Some(p);
                ds.profile_needed = false;
                ds.sync_buttons(conn);
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            client.call_blocking::<DialState>(Some(&id), &Command::DialGet(ProfileArgs { profile: p }))
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(ds) = &mut shell.dial_screen
                            && ds.device_id == req_id
                            && ds.selected_profile == Some(p)
                        {
                            match res {
                                Ok(st) => {
                                    ds.dial_choice = st.mode;
                                    ds.dial = Some(st);
                                    ds.error = None;
                                }
                                Err(e) => ds.error = Some(e.message),
                            }
                            ds.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            DialScreenAction::SelectDialMode(mode) => {
                ds.dial_choice = Some(mode);
                ds.sync_buttons(conn);
            }
            DialScreenAction::SetOledBrightness(b) => {
                ds.oled_brightness = b.min(100);
                ds.sync_buttons(conn);
            }
            DialScreenAction::OpenDialConfirm(sum, warn, snap) => {
                let dis = !conn || crate::components::check_notice::feature_locked(ds.caps.as_ref(), Feature::Dial);
                ds.dial_btn.open(dis, ds.busy, sum, warn, snap);
            }
            DialScreenAction::CancelDialConfirm => {
                ds.dial_btn.cancel();
            }
            DialScreenAction::OpenOledConfirm(sum, warn, snap) => {
                let dis = !conn || crate::components::check_notice::feature_locked(ds.caps.as_ref(), Feature::Oled);
                ds.oled_btn.open(dis, ds.busy, sum, warn, snap);
            }
            DialScreenAction::CancelOledConfirm => {
                ds.oled_btn.cancel();
            }
            DialScreenAction::ConfirmDialSave => {
                let snap = ds.dial_snapshot(conn);
                let dis = !conn || crate::components::check_notice::feature_locked(ds.caps.as_ref(), Feature::Dial);
                if !ds.dial_btn.confirm(dis, ds.busy, Some(&snap)) {
                    cx.notify();
                    return;
                }
                let (Some(profile), Some(mode)) = (ds.selected_profile, ds.dial_choice) else { return };
                ds.busy = true;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            client.call_blocking::<WriteResult<DialState>>(
                                Some(&id),
                                &Command::DialSet(uncoil_core::ipc::DialSetArgs {
                                    mode,
                                    profile,
                                    enabled: None,
                                    write: true,
                                }),
                            )
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(ds) = &mut shell.dial_screen
                            && ds.device_id == req_id
                        {
                            ds.busy = false;
                            match res {
                                Ok(wr) => {
                                    let label =
                                        wr.after.mode.map(crate::art::catalog::dial_mode_label).unwrap_or("Unknown");
                                    ds.dial_outcome = Some((format!("Device read back: {label}"), !wr.verified));
                                    if ds.selected_profile == Some(profile) {
                                        ds.dial_choice = wr.after.mode;
                                        ds.dial = Some(wr.after);
                                    }
                                }
                                Err(e) => ds.dial_outcome = Some((e.message, true)),
                            }
                            ds.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            DialScreenAction::ConfirmOledSave => {
                let snap = ds.oled_snapshot(conn);
                let dis = !conn || crate::components::check_notice::feature_locked(ds.caps.as_ref(), Feature::Oled);
                if !ds.oled_btn.confirm(dis, ds.busy, Some(&snap)) {
                    cx.notify();
                    return;
                }
                let b = ds.oled_brightness;
                ds.busy = true;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move {
                            client.call_blocking::<WriteResult<OledState>>(
                                Some(&id),
                                &Command::OledSet(OledSetArgs { brightness: Some(b), write: true }),
                            )
                        })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(ds) = &mut shell.dial_screen
                            && ds.device_id == req_id
                        {
                            ds.busy = false;
                            match res {
                                Ok(wr) => {
                                    let rb = wr.after.brightness.map(|x| format!("{x}%")).unwrap_or_else(|| "—".into());
                                    ds.oled_outcome = Some((format!("Device read back: {rb}"), !wr.verified));
                                    if let Some(v) = wr.after.brightness {
                                        ds.oled_brightness = v;
                                    }
                                    ds.oled = Some(wr.after);
                                }
                                Err(e) => ds.oled_outcome = Some((e.message, true)),
                            }
                            ds.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            DialScreenAction::RunCheck => {
                ds.checking = true;
                let req_id = id.clone();
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { client.call_blocking::<Vec<FeatureCheck>>(Some(&id), &Command::CheckRun) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        let conn = shell.is_device_connected(&req_id);
                        if let Some(ds) = &mut shell.dial_screen
                            && ds.device_id == req_id
                        {
                            ds.checking = false;
                            match res {
                                Ok(checks) => {
                                    if let Some(c) = &mut ds.caps {
                                        c.checks = checks;
                                    }
                                    ds.error = None;
                                }
                                Err(e) => ds.error = Some(e.message),
                            }
                            ds.sync_buttons(conn);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            DialScreenAction::Reload => {
                self.load_dial_screen_for(id, cx);
            }
        }
        cx.notify();
    }

    fn handle_device_info_action(&mut self, action: DeviceInfoAction, cx: &mut Context<Self>) {
        let Some(di) = &mut self.device_info else { return };
        match action {
            DeviceInfoAction::ToggleTech(open) => di.tech_open = open,
            DeviceInfoAction::CopyDiagnostics(text) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                di.copied = true;
            }
            DeviceInfoAction::RunChecks => {
                let id = di.device_id.clone();
                let req_id = id.clone();
                di.checking = true;
                let client = self.daemon.clone();
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_executor()
                        .spawn(async move { client.call_blocking::<Vec<FeatureCheck>>(Some(&id), &Command::CheckRun) })
                        .await;
                    let _ = this.update(cx, |shell, cx| {
                        if let Some(di) = &mut shell.device_info
                            && di.device_id == req_id
                        {
                            di.checking = false;
                            match res {
                                Ok(checks) => {
                                    if let Some(c) = &mut di.caps {
                                        c.checks = checks;
                                    }
                                    di.error = None;
                                }
                                Err(e) => di.error = Some(e.message),
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub fn handle_settings_action(&mut self, action: AppSettingsAction, cx: &mut Context<Self>) {
        let prev = self.settings.clone();
        let mut next = prev.clone();
        match action {
            AppSettingsAction::SetTheme(t) => next.theme = t,
            AppSettingsAction::SetCloseToTray(v) => {
                if !next.start_in_tray {
                    next.close_to_tray = v;
                }
            }
            AppSettingsAction::SetStartInTray(v) => next.start_in_tray = v,
            AppSettingsAction::SetBatteryNotifications(v) => next.battery_notifications = v,
            AppSettingsAction::SetBatteryThreshold(v) => next.battery_threshold = v,
        }
        match settings::save_with_autostart(next.clone(), &prev) {
            Ok(saved) => {
                self.settings = saved.clone();
                self.settings_error = None;
                (self.callbacks.on_settings_changed)(&saved, cx);
            }
            Err(e) => {
                // Always apply theme override in-memory for immediate visual feedback even if disk fails.
                self.settings.theme = next.theme;
                self.settings_error = Some(e);
            }
        }
        cx.notify();
    }

    fn handle_engine_action(&mut self, action: EngineViewAction, cx: &mut Context<Self>) {
        match action {
            EngineViewAction::RetryConnection => {
                self.poll_once(cx);
            }
            EngineViewAction::OpenConfigDir => {
                if let Err(e) = daemon::open_config_dir() {
                    self.engine_view.action_message = Some((e, true));
                }
            }
            EngineViewAction::CopyDiagnostics(text) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.engine_view.copied = true;
            }
            EngineViewAction::ToggleLog(open) => {
                self.engine_view.log_open = open;
                if open && self.engine_view.log.is_none() {
                    self.refresh_engine_log(cx);
                }
            }
            EngineViewAction::RefreshLog => {
                self.refresh_engine_log(cx);
            }
            EngineViewAction::Control(act) => {
                self.engine_view.busy = true;
                cx.spawn(async move |this, cx| {
                    let res = cx.background_executor().spawn(async move { daemon::run_engine_control(act) }).await;
                    let _ = this.update(cx, |shell, cx| {
                        shell.engine_view.busy = false;
                        shell.engine_view.action_message = match res {
                            Ok(()) => Some((
                                match act {
                                    EngineAction::Start => "Asked the engine to start. Checking status…".into(),
                                    EngineAction::Restart => "Asked the engine to restart. Checking status…".into(),
                                },
                                false,
                            )),
                            Err(e) => Some((e, true)),
                        };
                        shell.poll_once(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn refresh_engine_log(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { daemon::read_engine_log(Some(200)) }).await;
            let _ = this.update(cx, |shell, cx| {
                match res {
                    Ok(log) => {
                        shell.engine_view.log = Some(log);
                        shell.engine_view.log_error = None;
                    }
                    Err(e) => shell.engine_view.log_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn maybe_tick_animation(&mut self, window: &mut Window) {
        let on_desk =
            matches!(self.active_page, RailPage::Lighting | RailPage::Studio) && self.active_tab == ActiveTab::Desk;
        if !on_desk {
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_at).as_secs_f32();
        self.last_frame_at = now;
        let advanced = self.viewport.borrow_mut().advance(dt, self.reduced_motion);
        if advanced {
            window.request_animation_frame();
        }
    }
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.maybe_tick_animation(window);
        let theme = self.current_theme(window);
        let viewport_w = f32::from(window.viewport_size().width);
        let rail_w = if viewport_w < RAIL_BREAKPOINT { RAIL_W_NARROW } else { RAIL_W_WIDE };
        let conn_ids = self.connected_ids();
        let conn_set: HashSet<String> = conn_ids.iter().cloned().collect();
        let external = self.status.as_ref().map(|s| s.openrgb.devices.as_slice()).unwrap_or(&[]);

        // ---- Top Bar (52px) --------------------------------------------------------------------
        let spiral_col = theme.ink;
        let brand = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pr(px(12.0))
            .child(
                div().w(px(20.0)).h(px(20.0)).child(
                    canvas(
                        |_b: Bounds<Pixels>, _w, _cx| {},
                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _cx| {
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let s = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / 24.0;
                            if let Some(path) = build_stroke_path(spiral_cmds(), px(1.8), |lx, ly| {
                                point(px(ox + lx * s), px(oy + ly * s))
                            }) {
                                window.paint_path(path, spiral_col);
                            }
                        },
                    )
                    .size_full(),
                ),
            )
            .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(theme.ink).child("uncoil"));

        let mut tabs_row = div()
            .id("top-tabs")
            .role(Role::TabList)
            .aria_label("Desk and devices")
            .flex()
            .items_center()
            .gap(px(3.0))
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden();

        let desk_on = self.active_tab == ActiveTab::Desk;
        tabs_row = tabs_row.child(
            div()
                .id("tab-desk")
                .role(Role::Tab)
                .aria_label("Desk")
                .focusable()
                .tab_stop(desk_on)
                .h(px(34.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .rounded(px(RADIUS_MD))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if desk_on { theme.ink } else { theme.ink_2 })
                .when(desk_on, |s| s.bg(theme.surface_2))
                .hover({
                    let s2 = theme.surface_2;
                    move |h| h.bg(s2)
                })
                .on_click(cx.listener(|this, _, _, cx| this.select_tab(ActiveTab::Desk, cx)))
                .child("Desk"),
        );

        let dev_tabs = self.ordered_device_tabs();

        for (idx, (id, label, is_exp)) in dev_tabs.iter().enumerate() {
            let is_on = self.active_tab == ActiveTab::Device(id.clone());
            let online = conn_set.contains(id);
            let bat = if online { self.battery_cache.get(id) } else { None };
            let bat_txt = bat.and_then(|b| {
                b.battery_pct.map(|p| if b.charging == Some(true) { format!("{p}%⚡") } else { format!("{p}%") })
            });
            let click_id = id.clone();
            let aria: SharedString = match &bat_txt {
                Some(b) => format!("{label} ({b})").into(),
                None => label.clone().into(),
            };
            tabs_row = tabs_row.child(
                div()
                    .id(("tab-dev", idx))
                    .role(Role::Tab)
                    .aria_label(aria)
                    .focusable()
                    .tab_stop(is_on)
                    .h(px(34.0))
                    .px(px(12.0))
                    .max_w(px(200.0))
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .rounded(px(RADIUS_MD))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_on { theme.ink } else { theme.ink_2 })
                    .when(is_on, |s| s.bg(theme.surface_2))
                    .hover({
                        let s2 = theme.surface_2;
                        move |h| h.bg(s2)
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_tab(ActiveTab::Device(click_id.clone()), cx)),
                    )
                    .child(status_dot(online, false, &theme))
                    .child(div().min_w(px(0.0)).truncate().child(label.clone()))
                    .when(*is_exp, |s| {
                        s.child(div().flex_shrink_0().text_size(px(10.5)).text_color(theme.ink_3).child("Exp"))
                    })
                    .when_some(bat_txt, |s, b| {
                        s.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(theme.surface_3)
                                .text_size(px(10.5))
                                .text_color(theme.ink_2)
                                .child(b),
                        )
                    }),
            );
        }

        let engine_running = self.status.is_some();
        let app_build_opt = build_info::build_option();
        let build_mismatch = self.status.as_ref().is_some_and(|s| {
            !build_info::matches(&s.version, s.build.as_deref(), build_info::VERSION, app_build_opt.as_deref())
        });
        let engine_pill_label = if !self.status_known {
            "Engine: Checking…"
        } else if engine_running && build_mismatch {
            "Engine: Build differs"
        } else if engine_running {
            "Engine: Running"
        } else {
            "Engine: Not running"
        };
        let settings_on = self.active_tab == ActiveTab::Settings;

        let top_bar = div()
            .id("top-bar")
            .h(px(TOP_BAR_H))
            .w_full()
            .px(px(14.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(theme.raised)
            .border_b_1()
            .border_color(theme.seam)
            .child(brand)
            .child(tabs_row)
            .child(
                quiet_button("engine-pill", engine_pill_label, false, &theme)
                    .flex_shrink_0()
                    .h(px(30.0))
                    .px(px(10.0))
                    .when(build_mismatch, |s| s.border_color(theme.warn))
                    .child(status_dot(
                        engine_running && !build_mismatch,
                        (self.status_known && !engine_running) || build_mismatch,
                        &theme,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_tab = ActiveTab::Settings;
                        this.active_page = RailPage::Engine;
                        cx.notify();
                    })),
            )
            .child(
                quiet_button("settings-btn", "Settings", false, &theme)
                    .flex_shrink_0()
                    .h(px(30.0))
                    .px(px(12.0))
                    .when(settings_on, |s| s.border_color(theme.select).bg(theme.surface_2))
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(ActiveTab::Settings, cx))),
            );

        // ---- Left Rail -------------------------------------------------------------------------
        let rail_items: Vec<(RailPage, &'static str)> = match &self.active_tab {
            ActiveTab::Desk => {
                vec![(RailPage::Lighting, "Lighting"), (RailPage::Studio, "Studio"), (RailPage::Looks, "Looks")]
            }
            ActiveTab::Settings => vec![(RailPage::AppSettings, "App"), (RailPage::Engine, "Engine")],
            ActiveTab::Device(id) => {
                let feats = self.device_info_for(id).map(|i| i.features.as_slice()).unwrap_or(&[]);
                let is_mouse = self.device_info_for(id).is_some_and(|i| i.kind == Kind::Mouse);
                let mut v = Vec::new();
                if feats.contains(&Feature::Keymap) {
                    v.push((RailPage::Keys, if is_mouse { "Buttons" } else { "Keys" }));
                }
                if feats.contains(&Feature::Actuation) {
                    v.push((RailPage::Actuation, "Actuation"));
                }
                if feats.contains(&Feature::Macros) {
                    v.push((RailPage::Macros, "Macros"));
                }
                if feats.contains(&Feature::Dial) || feats.contains(&Feature::Oled) {
                    v.push((RailPage::DialScreen, "Dial & Screen"));
                }
                v.push((RailPage::DeviceInfo, "Device info"));
                v
            }
        };

        let mut rail = div()
            .id("left-rail")
            .w(px(rail_w))
            .flex_shrink_0()
            .h_full()
            .p(px(12.0))
            .flex()
            .flex_col()
            .justify_between()
            .bg(theme.raised)
            .border_r_1()
            .border_color(theme.seam);

        let mut rail_nav = div().flex().flex_col().gap(px(4.0));
        let rail_heading = match &self.active_tab {
            ActiveTab::Desk => "Whole desk".to_string(),
            ActiveTab::Settings => "Settings".to_string(),
            ActiveTab::Device(id) => {
                self.device_info_for(id).map(|i| short_name(&i.name).to_string()).unwrap_or_else(|| "Device".into())
            }
        };
        rail_nav = rail_nav.child(
            div()
                .px(px(10.0))
                .pb(px(6.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink_3)
                .child(rail_heading),
        );
        for (idx, (page, label)) in rail_items.into_iter().enumerate() {
            let active = self.active_page == page;
            rail_nav = rail_nav.child(
                div()
                    .id(("rail-item", idx))
                    .role(Role::Button)
                    .aria_label(label)
                    .focusable()
                    .tab_stop(true)
                    .h(px(34.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_MD))
                    .text_size(px(13.0))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { theme.ink } else { theme.ink_2 })
                    .when(active, |s| s.bg(theme.surface_2))
                    .hover({
                        let s2 = theme.surface_2;
                        move |h| h.bg(s2)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.select_page(page, cx)))
                    .child(label),
            );
        }

        let mut rail_foot = div().flex().flex_col().gap(px(8.0));
        if self.store.conflict {
            rail_foot = rail_foot.child(
                div()
                    .p(px(10.0))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(theme.warn)
                    .bg(theme.surface)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.warn)
                            .child("Config changed outside"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                primary_button("rail-keep-mine", "Keep mine", false, &theme)
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.store.keep_mine();
                                        (this.callbacks.on_tray_sync)(&this.store, this.status.as_ref(), cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                quiet_button("rail-reload", "Reload", false, &theme).h(px(26.0)).px(px(8.0)).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        let _ = this.store.reload_from_disk();
                                        (this.callbacks.on_tray_sync)(&this.store, this.status.as_ref(), cx);
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
            );
        } else if self.reduced_motion {
            rail_foot = rail_foot.child(hint_text("Reduced motion active · live previews paused", &theme));
        } else if self.store.dirty {
            rail_foot = rail_foot.child(hint_text("Saving changes…", &theme));
        }

        rail = rail.child(rail_nav).child(rail_foot);

        // ---- Banners ---------------------------------------------------------------------------
        let mut banners = div().flex().flex_col().gap(px(6.0));
        if build_mismatch
            && !self.dismissed_build_mismatch
            && let Some(s) = &self.status
        {
            let app_v = build_info::full_version();
            let eng_v = if s.build.as_deref().is_some_and(|b| !b.trim().is_empty()) {
                build_info::version_with_build(&s.version, s.build.as_deref())
            } else {
                format!("{} (no build info)", s.version)
            };
            banners = banners.child(
                div()
                    .id("build-mismatch-banner")
                    .role(Role::Alert)
                    .aria_label("App and engine build mismatch")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(theme.warn)
                    .bg(theme.surface)
                    .child(outcome_line(
                        format!(
                            "App build {app_v} differs from running engine {eng_v}. Restart the engine or rebuild so both match."
                        ),
                        true,
                        &theme,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                quiet_button("banner-open-engine", "Engine details", false, &theme)
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = ActiveTab::Settings;
                                        this.active_page = RailPage::Engine;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                quiet_button("banner-dismiss-build", "Dismiss", false, &theme)
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dismissed_build_mismatch = true;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        if let Some(err) = &self.store.load_error {
            banners = banners.child(outcome_line(err.clone(), true, &theme));
        }
        if let Some(err) = &self.store.save_error
            && !self.store.conflict
        {
            banners = banners.child(outcome_line(err.clone(), true, &theme));
        }
        if self.store.conflict {
            banners = banners.child(
                div()
                    .id("conflict-banner")
                    .role(Role::Alert)
                    .aria_label("config.json was changed outside the app")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(theme.warn)
                    .bg(theme.surface)
                    .child(outcome_line(
                        "config.json was changed outside the app. Keep your changes or reload the file.",
                        true,
                        &theme,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                primary_button("banner-keep-mine", "Keep mine", false, &theme)
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.store.keep_mine();
                                        (this.callbacks.on_tray_sync)(&this.store, this.status.as_ref(), cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                quiet_button("banner-reload", "Reload", false, &theme)
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.store.reload_from_disk();
                                        (this.callbacks.on_tray_sync)(&this.store, this.status.as_ref(), cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        if let Some(s) = &self.status {
            for (idx, c) in s.conflicts.iter().enumerate() {
                if self.dismissed_conflicts.contains(&c.app) {
                    continue;
                }
                let app_name = c.app.clone();
                banners = banners.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .p(px(10.0))
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(theme.seam_2)
                        .bg(theme.surface)
                        .child(outcome_line(format!("{}: {}", c.app, c.detail), true, &theme))
                        .child(
                            quiet_button(("dismiss-conflict", idx), "Dismiss", false, &theme)
                                .h(px(26.0))
                                .px(px(8.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dismissed_conflicts.insert(app_name.clone());
                                    cx.notify();
                                })),
                        ),
                );
            }
        }

        // ---- Main View Content -----------------------------------------------------------------
        let entity = cx.entity();
        let main_view = match self.active_page {
            RailPage::Lighting => {
                let desk = self.desk_cache.get(&conn_ids, external, &self.store.config.desk);
                let vp_snapshot = self.viewport.borrow().clone();
                let vp_ref = self.viewport.clone();
                let ent = entity.clone();
                let on_action = Rc::new(move |act: LightingAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_lighting_action(act, cx));
                });
                render_lighting_view(
                    &self.lighting,
                    &self.store.config,
                    desk,
                    &vp_snapshot,
                    vp_ref,
                    &conn_set,
                    external,
                    self.reduced_motion,
                    self.store.can_undo(),
                    self.store.can_redo(),
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::Studio => {
                let desk = self.desk_cache.get(&conn_ids, external, &self.store.config.desk);
                let vp_snapshot = self.viewport.borrow().clone();
                let vp_ref = self.viewport.clone();
                let ent = entity.clone();
                let on_action = Rc::new(move |act: StudioAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_studio_action(act, cx));
                });
                render_studio_view(
                    &self.studio,
                    &self.store.config,
                    desk,
                    &vp_snapshot,
                    vp_ref,
                    &conn_set,
                    self.reduced_motion,
                    self.store.can_undo(),
                    self.store.can_redo(),
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::Looks => {
                let ent = entity.clone();
                let on_action = Rc::new(move |act: LooksAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_looks_action(act, cx));
                });
                let auto_look = self.status.as_ref().and_then(|s| s.look.as_deref());
                render_looks_view(
                    &self.looks,
                    &self.store.config,
                    auto_look,
                    &self.looks_name_focus,
                    &self.looks_prog_focus,
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::Keys => {
                let id = match &self.active_tab {
                    ActiveTab::Device(id) => id.clone(),
                    _ => String::new(),
                };
                let (name, kind) = self
                    .device_info_for(&id)
                    .map(|i| (i.name.clone(), i.kind))
                    .unwrap_or_else(|| ("Device".to_string(), Kind::Keyboard));
                let desk = self.desk_cache.get(&conn_ids, external, &self.store.config.desk);
                let placed: Option<PlacedDevice> =
                    desk.devices.iter().find(|(_, d)| d.id == id).map(|(_, d)| d.clone());
                let online = conn_set.contains(&id);
                let st = self.keys.clone().unwrap_or_else(|| KeysViewState::for_device(id));
                let ent = entity.clone();
                let on_action = Rc::new(move |act: KeysAction, w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_keys_action(act, w, cx));
                });
                render_keys_view(
                    &st,
                    &name,
                    kind,
                    placed.as_ref(),
                    online,
                    &self.keys_search_focus,
                    &self.keys_capture_focus,
                    &self.keys_review_focus,
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::Actuation => {
                let id = match &self.active_tab {
                    ActiveTab::Device(id) => id.clone(),
                    _ => String::new(),
                };
                let name = self.device_info_for(&id).map(|i| i.name.clone()).unwrap_or_else(|| "Device".to_string());
                let desk = self.desk_cache.get(&conn_ids, external, &self.store.config.desk);
                let placed: Option<PlacedDevice> =
                    desk.devices.iter().find(|(_, d)| d.id == id).map(|(_, d)| d.clone());
                let online = conn_set.contains(&id);
                let st = self.actuation.clone().unwrap_or_else(|| ActuationViewState::for_device(id));
                let ent = entity.clone();
                let on_action = Rc::new(move |act: ActuationAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_actuation_action(act, cx));
                });
                render_actuation_view(
                    &st,
                    &name,
                    placed.as_ref(),
                    online,
                    &self.actuation_save_focus,
                    &self.actuation_restore_focus,
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::Macros => {
                let id = match &self.active_tab {
                    ActiveTab::Device(id) => id.clone(),
                    _ => String::new(),
                };
                let (name, kind) = self
                    .device_info_for(&id)
                    .map(|i| (i.name.clone(), i.kind))
                    .unwrap_or_else(|| ("Device".to_string(), Kind::Keyboard));
                let online = conn_set.contains(&id);
                let st = self.macros.clone().unwrap_or_else(|| MacrosViewState::for_device(id));
                let ent = entity.clone();
                let on_action = Rc::new(move |act: MacrosAction, w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_macros_action(act, w, cx));
                });
                render_macros_view(
                    &st,
                    &name,
                    kind,
                    online,
                    &self.macros_name_focus,
                    &self.macros_steps_focus,
                    &self.macros_record_focus,
                    &self.macros_save_focus,
                    &self.macros_delete_focus,
                    viewport_w - rail_w,
                    &theme,
                    on_action,
                )
            }
            RailPage::DialScreen => {
                let id = match &self.active_tab {
                    ActiveTab::Device(id) => id.clone(),
                    _ => String::new(),
                };
                let name = self.device_info_for(&id).map(|i| i.name.as_str()).unwrap_or("Device");
                let online = conn_set.contains(&id);
                let st = self.dial_screen.clone().unwrap_or_else(|| DialScreenViewState::for_device(id));
                let ent = entity.clone();
                let on_action = Rc::new(move |act: DialScreenAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_dial_screen_action(act, cx));
                });
                render_dial_screen_view(
                    &st,
                    name,
                    online,
                    &self.dial_write_focus,
                    &self.oled_write_focus,
                    &theme,
                    on_action,
                )
            }
            RailPage::DeviceInfo => {
                let id = match &self.active_tab {
                    ActiveTab::Device(id) => id.clone(),
                    _ => String::new(),
                };
                let (name, kind) = self
                    .device_info_for(&id)
                    .map(|i| (i.name.clone(), i.kind))
                    .unwrap_or_else(|| ("Device".to_string(), Kind::Other));
                let dev_status = self.status.as_ref().and_then(|s| s.devices.iter().find(|d| d.id == id));
                let eng_ver = self
                    .status
                    .as_ref()
                    .map(|s| uncoil_core::build_info::version_with_build(&s.version, s.build.as_deref()));
                let desk = self.desk_cache.get(&conn_ids, external, &self.store.config.desk);
                let leds = desk.devices.iter().find(|(_, d)| d.id == id).map(|(_, d)| d.shapes.len());
                let st = self.device_info.clone().unwrap_or_else(|| DeviceInfoViewState::for_device(id));
                let ent = entity.clone();
                let on_action = Rc::new(move |act: DeviceInfoAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_device_info_action(act, cx));
                });
                render_device_info_view(&st, &name, kind, dev_status, eng_ver.as_deref(), leds, &theme, on_action)
            }
            RailPage::AppSettings => {
                let ent = entity.clone();
                let on_action = Rc::new(move |act: AppSettingsAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_settings_action(act, cx));
                });
                render_app_settings_view(&self.settings, self.settings_error.as_deref(), &theme, on_action)
            }
            RailPage::Engine => {
                let ent = entity.clone();
                let on_action = Rc::new(move |act: EngineViewAction, _w: &mut Window, cx: &mut App| {
                    ent.update(cx, |this, cx| this.handle_engine_action(act, cx));
                });
                render_engine_view(
                    &self.engine_view,
                    self.status.as_ref(),
                    self.status_known,
                    self.pipe_reachable,
                    self.daemon.pipe(),
                    &theme,
                    on_action,
                )
            }
        };

        let _ = HashMap::<String, DialMode>::new();
        let _ = Theme::System;

        div()
            .id("app-root")
            .role(Role::Application)
            .aria_label("uncoil desktop app")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &UndoLighting, _, cx| {
                if this.store.undo() {
                    this.schedule_save(cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &RedoLighting, _, cx| {
                if this.store.redo() {
                    this.schedule_save(cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.select_tab(ActiveTab::Settings, cx)))
            .on_action(cx.listener(|this, _: &Tab1, _, cx| this.select_tab_index(0, cx)))
            .on_action(cx.listener(|this, _: &Tab2, _, cx| this.select_tab_index(1, cx)))
            .on_action(cx.listener(|this, _: &Tab3, _, cx| this.select_tab_index(2, cx)))
            .on_action(cx.listener(|this, _: &Tab4, _, cx| this.select_tab_index(3, cx)))
            .on_action(cx.listener(|this, _: &Tab5, _, cx| this.select_tab_index(4, cx)))
            .on_action(cx.listener(|this, _: &Tab6, _, cx| this.select_tab_index(5, cx)))
            .on_action(cx.listener(|this, _: &Tab7, _, cx| this.select_tab_index(6, cx)))
            .on_action(cx.listener(|this, _: &Tab8, _, cx| this.select_tab_index(7, cx)))
            .on_action(cx.listener(|this, _: &Tab9, _, cx| this.select_tab_index(8, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ground)
            .text_color(theme.ink)
            .child(top_bar)
            .child(
                div().flex().flex_row().flex_1().min_h(px(0.0)).child(rail).child(
                    div()
                        .id("main-scroll")
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .p(px(22.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(banners)
                        .child(main_view),
                ),
            )
    }
}
