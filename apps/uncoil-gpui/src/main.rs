//! `uncoil-gpui` entrypoint: single-instance guard, `QuitMode::Explicit`, `--tray` zero-window
//! startup, native app menus routing `Cmd/Ctrl+Q` through synchronous close-flush, macOS Dock
//! `on_reopen`, `tray-icon 0.29` event bridge via `async-channel`, and battery monitor.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{
    App, Bounds, Global, QuitMode, SystemNotification, WindowBounds, WindowHandle, WindowOptions, prelude::*, px, size,
};
#[cfg(target_os = "macos")]
use gpui::{Menu, MenuItem, SystemMenuType};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use uncoil_core::config::Status;
use uncoil_gpui::battery::{self, BatteryCache, BatteryWatch, INITIAL_FETCH, INTERVAL, RETRY_EMPTY};
use uncoil_gpui::daemon::DaemonClient;
use uncoil_gpui::settings::{AppSettings, TRAY_ARG};
use uncoil_gpui::shell::{AppShell, QuitApp, RedoLighting, ShellCallbacks, UndoLighting, bind_shortcuts};
use uncoil_gpui::store::ConfigStore;
use uncoil_gpui::theme::window_size_for_screen;
use uncoil_gpui::tray::{self, TrayHandle, TrayMsg, TrayState};

struct RuntimeState {
    window: Option<WindowHandle<AppShell>>,
    opening_window: bool,
    store: ConfigStore,
    settings: AppSettings,
    daemon: DaemonClient,
    battery_cache: BatteryCache,
    tray_state: Arc<TrayState>,
    tray_handle: Option<TrayHandle>,
    last_engine_running: bool,
}

impl Global for RuntimeState {}

#[cfg(target_os = "macos")]
fn install_app_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new("uncoil").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Quit uncoil", QuitApp),
        ]),
        Menu::new("Edit").items([MenuItem::action("Undo", UndoLighting), MenuItem::action("Redo", RedoLighting)]),
        Menu::new("View").items([]),
        Menu::new("Window").items([]),
    ]);
}

#[cfg(not(target_os = "macos"))]
fn install_app_menus(_cx: &mut App) {}

fn sync_tray_menu(cx: &mut App, force: bool) {
    let (config, running, batteries, tray_state) = {
        let rt = cx.global::<RuntimeState>();
        let cfg = rt.store.config.clone();
        let running = rt.last_engine_running;
        let bats = if running { rt.battery_cache.list() } else { Vec::new() };
        (cfg, running, bats, rt.tray_state.clone())
    };
    tray_state.remember_brightness(config.brightness);
    let sig = tray_state.snapshot(&config, running, &batteries);
    if let Some(handle) = cx.global::<RuntimeState>().tray_handle.as_ref() {
        tray::apply_menu(&handle.icon, &tray_state, sig, force);
    }
}

fn request_quit(cx: &mut App) {
    let maybe_win = cx.global::<RuntimeState>().window;
    if let Some(win) = maybe_win {
        let flushed = win.update(cx, |shell, _window, cx| shell.flush_now(cx)).unwrap_or(Ok(()));
        if flushed.is_err() {
            // Keep window open so the user can resolve conflict/save error before exiting.
            cx.activate(true);
            return;
        }
        let cfg = win.read_with(cx, |s, _| s.store.clone()).ok();
        if let Some(store) = cfg {
            cx.global_mut::<RuntimeState>().store = store;
        }
    } else if cx.global_mut::<RuntimeState>().store.flush_now().is_err() {
        open_or_focus_main_window(cx);
        return;
    }
    cx.quit();
}

fn open_or_focus_main_window(cx: &mut App) {
    if let Some(win) = cx.global::<RuntimeState>().window {
        let activated = win.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        if activated.is_ok() {
            return;
        }
        cx.global_mut::<RuntimeState>().window = None;
    }

    let (win_w, win_h) = cx
        .primary_display()
        .map(|d| {
            let b = d.bounds();
            window_size_for_screen(f32::from(b.size.width) as f64, f32::from(b.size.height) as f64)
        })
        .unwrap_or((1280.0, 800.0));
    let bounds = Bounds::centered(None, size(px(win_w as f32), px(win_h as f32)), cx);

    let (store, settings, daemon, battery_cache) = {
        let rt = cx.global::<RuntimeState>();
        (rt.store.clone(), rt.settings.clone(), rt.daemon.clone(), rt.battery_cache.clone())
    };

    let callbacks = ShellCallbacks {
        on_tray_sync: Rc::new(|store: &ConfigStore, status: Option<&Status>, cx: &mut App| {
            {
                let rt = cx.global_mut::<RuntimeState>();
                rt.store = store.clone();
                rt.last_engine_running = status.is_some();
            }
            sync_tray_menu(cx, false);
        }),
        on_settings_changed: Rc::new(|s: &AppSettings, cx: &mut App| {
            cx.global_mut::<RuntimeState>().settings = s.clone();
        }),
    };

    if cx.global::<RuntimeState>().opening_window {
        return;
    }
    cx.global_mut::<RuntimeState>().opening_window = true;

    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(1024.0), px(680.0))),
            titlebar: Some(gpui::TitlebarOptions { title: Some("uncoil".into()), ..Default::default() }),
            focus: true,
            show: true,
            ..Default::default()
        },
        move |window, cx| {
            let entity =
                cx.new(|cx| AppShell::new(store, settings, daemon, battery_cache, true, callbacks, window, cx));
            let ent_close = entity.clone();
            window.on_window_should_close(cx, move |_window, cx| {
                let flushed = ent_close.update(cx, |shell, cx| {
                    let res = shell.flush_now(cx);
                    if res.is_ok() {
                        (shell.callbacks.on_tray_sync)(&shell.store, shell.status.as_ref(), cx);
                    }
                    res
                });
                if flushed.is_err() {
                    return false;
                }
                let hide_to_tray = cx.global::<RuntimeState>().settings.hide_on_close();
                cx.global_mut::<RuntimeState>().window = None;
                if !hide_to_tray {
                    cx.quit();
                }
                true
            });
            entity
        },
    );

    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let rt = cx.global_mut::<RuntimeState>();
            rt.opening_window = false;
            if let Ok(win) = result {
                rt.window = Some(win);
                cx.activate(true);
            }
        });
    })
    .detach();
}

fn handle_tray_menu_id(id: &str, cx: &mut App) {
    match id {
        tray::OPEN_ID => open_or_focus_main_window(cx),
        tray::QUIT_ID => request_quit(cx),
        tray::BRIGHTNESS_100 => apply_tray_brightness(1.0, cx),
        tray::BRIGHTNESS_50 => apply_tray_brightness(0.5, cx),
        tray::BRIGHTNESS_25 => apply_tray_brightness(0.25, cx),
        tray::BRIGHTNESS_0 => apply_tray_brightness(0.0, cx),
        tray::BRIGHTNESS_RESTORE => {
            let target = cx.global::<RuntimeState>().tray_state.restore_target();
            apply_tray_brightness(target, cx);
        }
        other => {
            if let Some(look_name) = other.strip_prefix(tray::LOOK_PREFIX) {
                apply_tray_look(look_name, cx);
            } else if let Some(kind) = other.strip_prefix(tray::EFFECT_PREFIX) {
                apply_tray_effect(kind, cx);
            }
        }
    }
}

fn apply_tray_effect(kind: &str, cx: &mut App) {
    let tray_state = cx.global::<RuntimeState>().tray_state.clone();
    let mut store = ConfigStore::default_path();
    if store.load().is_ok() && tray::kind_of(&store.config.effect).as_deref() != Some(kind) {
        tray_state.remember(&store.config.effect);
        if let Some(next) = tray_state.remembered_effect(kind).or_else(|| tray::default_effect(kind)) {
            store.config.effect = next;
            if store.save_now(false).is_ok() {
                reload_open_window_config(cx);
            }
        }
    }
    sync_tray_menu(cx, true);
}

fn apply_tray_look(look_name: &str, cx: &mut App) {
    let tray_state = cx.global::<RuntimeState>().tray_state.clone();
    let mut store = ConfigStore::default_path();
    if store.load().is_ok()
        && let Some(look) = store.config.looks.iter().find(|l| l.name == look_name).cloned()
        && !store.config.shows(&look)
    {
        tray_state.remember(&store.config.effect);
        tray_state.remember_brightness(store.config.brightness);
        store.config.effect = look.effect;
        store.config.brightness = look.brightness.clamp(0.0, 1.0);
        store.config.saturation = look.saturation.clamp(0.0, 1.0);
        if store.save_now(false).is_ok() {
            reload_open_window_config(cx);
        }
    }
    sync_tray_menu(cx, true);
}

fn apply_tray_brightness(level: f32, cx: &mut App) {
    let tray_state = cx.global::<RuntimeState>().tray_state.clone();
    let mut store = ConfigStore::default_path();
    if store.load().is_ok() {
        tray_state.remember_brightness(store.config.brightness);
        store.config.brightness = level.clamp(0.0, 1.0);
        if store.save_now(false).is_ok() {
            reload_open_window_config(cx);
        }
    }
    sync_tray_menu(cx, true);
}

fn reload_open_window_config(cx: &mut App) {
    let maybe_win = cx.global::<RuntimeState>().window;
    if let Some(win) = maybe_win {
        let _ = win.update(cx, |shell, _, cx| {
            let _ = shell.store.reload_if_clean_or_flag_conflict();
            cx.notify();
        });
    }
    let _ = cx.global_mut::<RuntimeState>().store.reload_from_disk();
}

fn spawn_tray_listener(rx: async_channel::Receiver<TrayMsg>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Ok(msg) = rx.recv().await {
            cx.update(|cx| match msg {
                TrayMsg::Menu(id) => handle_tray_menu_id(&id, cx),
                TrayMsg::LeftClick => open_or_focus_main_window(cx),
                TrayMsg::Hover => sync_tray_menu(cx, false),
            });
        }
    })
    .detach();
}

fn spawn_battery_monitor(daemon: DaemonClient, cache: BatteryCache, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut watch = BatteryWatch::default();
        cx.background_executor().timer(INITIAL_FETCH).await;
        loop {
            let client = daemon.clone();
            let readings = cx.background_executor().spawn(async move { battery::fetch_readings(&client) }).await;
            let now = battery::now_unix();
            cache.update(&readings, now);
            let is_empty = readings.is_empty();
            cx.update(|cx| {
                let settings = cx.global::<RuntimeState>().settings.clone();
                if settings.battery_notifications {
                    for (name, alert) in watch.check(&readings, settings.battery_threshold) {
                        let (title, body) = battery::words(&name, alert);
                        cx.show_system_notification(SystemNotification {
                            tag: format!("uncoil-battery-{name}").into(),
                            title: title.into(),
                            body: body.into(),
                            actions: Vec::new(),
                        });
                    }
                }
                sync_tray_menu(cx, false);
                if let Some(win) = cx.global::<RuntimeState>().window {
                    let _ = win.update(cx, |_, _, cx| cx.notify());
                }
            });
            let delay: Duration = if is_empty { RETRY_EMPTY } else { INTERVAL };
            cx.background_executor().timer(delay).await;
        }
    })
    .detach();
}

fn single_instance_key() -> String {
    #[cfg(target_os = "macos")]
    {
        let dir = uncoil_core::config::Config::state_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            dir.join("uncoil-gpui.lock").to_string_lossy().into_owned()
        } else {
            std::env::temp_dir().join("uncoil-gpui.lock").to_string_lossy().into_owned()
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        "io.github.justinthevoid.uncoil.gpui".to_string()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let start_in_tray = args.iter().any(|a| a == TRAY_ARG);
    let allow_multiple = args.iter().any(|a| a == "--allow-multiple");

    let _instance_guard = if allow_multiple {
        None
    } else {
        match single_instance::SingleInstance::new(&single_instance_key()) {
            Ok(inst) if inst.is_single() => Some(inst),
            Ok(_) => return,
            Err(_) => None,
        }
    };

    let app = gpui_platform::application().with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| {
        if cx.has_global::<RuntimeState>() {
            open_or_focus_main_window(cx);
        }
    });
    app.run(move |cx: &mut App| {
        cx.set_app_identity("io.github.justinthevoid.uncoil.gpui", "uncoil");
        bind_shortcuts(cx);
        cx.on_action(|_: &QuitApp, cx| request_quit(cx));
        install_app_menus(cx);

        let mut store = ConfigStore::default_path();
        let _ = store.load();
        let settings = AppSettings::load();
        let daemon = DaemonClient::from_env();
        let battery_cache = BatteryCache::default();
        let tray_state = Arc::new(TrayState::default());
        tray_state.remember_brightness(store.config.brightness);
        let running = daemon.read_status_blocking().is_some();
        let init_sig = tray_state.snapshot(&store.config, running, &[]);

        let (tray_handle, tray_rx) = match tray::create_tray(&init_sig) {
            Ok(h) => {
                tray_state.set_shown(init_sig);
                let rx = h.rx.clone();
                (Some(h), Some(rx))
            }
            Err(e) => {
                eprintln!("uncoil-gpui: tray icon unavailable: {e}");
                (None, None)
            }
        };

        cx.set_global(RuntimeState {
            window: None,
            opening_window: false,
            store,
            settings,
            daemon: daemon.clone(),
            battery_cache: battery_cache.clone(),
            tray_state,
            tray_handle,
            last_engine_running: running,
        });

        if let Some(rx) = tray_rx {
            spawn_tray_listener(rx, cx);
        }
        spawn_battery_monitor(daemon, battery_cache, cx);

        if !start_in_tray {
            open_or_focus_main_window(cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::single_instance_key;

    #[test]
    fn single_instance_key_is_absolute_lock_file_on_macos() {
        let key = single_instance_key();
        #[cfg(target_os = "macos")]
        {
            let path = std::path::Path::new(&key);
            assert!(path.is_absolute(), "expected absolute lock path on macOS, got {key}");
            assert_eq!(
                path.file_name().and_then(|n| n.to_str()),
                Some("uncoil-gpui.lock"),
                "expected lock file named uncoil-gpui.lock, got {key}"
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(key, "io.github.justinthevoid.uncoil.gpui");
        }
    }
}
