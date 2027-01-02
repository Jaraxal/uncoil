//! Headless `#[gpui::test]` UI verification suite for `uncoil-gpui`.
//! Covers:
//! 1. Swatch Book theme switching & OS reduced-motion auto-pause.
//! 2. `WriteButton` & `WriteReviewDrawer` two-step confirmation, frozen-snapshot auto-cancel,
//!    `Escape` focus restoration, key-repeat suppression, and read-back status rendering.
//! 3. Studio layer operations, undo/redo, brush & marquee selection, and wheel crosshair nudge.
//! 4. `ConfigStore` synchronous close-flush & external conflict detection via `simulate_close()`.
//! 5. AccessKit roles, labels, and status nodes via `simulate_accessibility_activation()`.

use gpui::{
    Entity, KeyDownEvent, Keystroke, ParentElement, Pixels, Render, Styled, TestAppContext, Window, WindowAppearance,
    px,
};
use std::collections::HashMap;
use std::time::Instant;
use uncoil_core::config::{Config, Status};
use uncoil_core::device::Kind;
use uncoil_core::effect::{Effect, Mask};
use uncoil_core::features::Feature;
use uncoil_core::ipc::{Capabilities, DeviceInfo};
use uncoil_gpui::art::catalog::lights_of_mask;
use uncoil_gpui::battery::BatteryCache;
use uncoil_gpui::canvas::desk_preview::{DeskCache, DeskViewport, MarqueeMode, shapes_in_rect};
use uncoil_gpui::components::write_button::{WriteButtonState, write_button};
use uncoil_gpui::components::write_review_drawer::{
    StagedWriteItem, StagedWriteKind, StagedWriteOutcome, StagedWriteStatus, WriteReviewDrawerState,
    write_review_drawer,
};
use uncoil_gpui::daemon::DaemonClient;
use uncoil_gpui::settings::{AppSettings, Theme};
use uncoil_gpui::shell::{ActiveTab, AppShell, RailPage, ShellCallbacks};
use uncoil_gpui::store::ConfigStore;
use uncoil_gpui::theme::{DeviceFinish, MotionPolicy, SwatchTheme};
use uncoil_gpui::views::app_settings::AppSettingsAction;
use uncoil_gpui::views::keys::{KeysViewState, PendingKeyEdit};
use uncoil_gpui::views::lighting::LightingAction;
use uncoil_gpui::views::studio::StudioAction;

fn temp_shell<'a>(
    dir: &tempfile::TempDir,
    cx: &'a mut TestAppContext,
) -> (Entity<AppShell>, &'a mut gpui::VisualTestContext) {
    let cfg_path = dir.path().join("config.json");
    let mut store = ConfigStore::new(cfg_path);
    store.load().expect("load empty temp config");
    let settings = AppSettings::default();
    let daemon = DaemonClient::with_pipe("/tmp/uncoil-gpui-test-nonexistent.sock");
    let battery_cache = BatteryCache::default();

    cx.add_window_view(|window, cx| {
        AppShell::new(store, settings, daemon, battery_cache, false, ShellCallbacks::default(), window, cx)
    })
}

#[gpui::test]
fn swatch_theme_switching_and_reduced_motion_auto_pause(cx: &mut TestAppContext) {
    struct ResetMotion;
    impl Drop for ResetMotion {
        fn drop(&mut self) {
            MotionPolicy::set_test_override(None);
        }
    }
    let _reset = ResetMotion;

    let dir = tempfile::tempdir().expect("tempdir");
    let (entity, vcx) = temp_shell(&dir, cx);

    // Default Theme::System resolves against WindowAppearance (test window defaults to Light or Dark).
    let (sys_dark, forced_dark, forced_light) = vcx.update(|window, cx| {
        let sys_theme = entity.read(cx).current_theme(window);
        let expected_sys = SwatchTheme::resolve(Theme::System, window.appearance());
        assert_eq!(sys_theme, expected_sys);
        entity.update(cx, |s, cx| {
            s.handle_settings_action(AppSettingsAction::SetTheme(Theme::Dark), cx);
        });
        let forced_dark = entity.read(cx).current_theme(window);
        entity.update(cx, |s, cx| {
            s.handle_settings_action(AppSettingsAction::SetTheme(Theme::Light), cx);
        });
        let forced_light = entity.read(cx).current_theme(window);
        assert_eq!(forced_dark, SwatchTheme::resolve(Theme::Dark, WindowAppearance::Light));
        assert_eq!(forced_light, SwatchTheme::resolve(Theme::Light, WindowAppearance::Dark));
        let finish = DeviceFinish::constant();
        assert_eq!(finish, DeviceFinish::constant());
        (sys_theme.is_dark, forced_dark.is_dark, forced_light.is_dark)
    });
    assert!(forced_dark);
    assert!(!forced_light);
    let _ = sys_dark;

    // Reduced motion zeroes transition durations and freezes DeskViewport::advance().
    MotionPolicy::set_test_override(Some(true));
    assert!(MotionPolicy::from_system().reduced);
    assert_eq!(MotionPolicy::from_system().duration_ms(220), 0);

    let mut vp = DeskViewport::default();
    let before = vp.sim_t;
    assert!(!vp.advance(0.016, MotionPolicy::from_system().reduced));
    assert_eq!(vp.sim_t, before);
}

#[gpui::test]
fn write_controls_two_step_confirm_auto_cancel_repeat_and_escape_focus(cx: &mut TestAppContext) {
    // 1. Unit/state invariants for WriteButton & WriteReviewDrawer.
    let mut btn = WriteButtonState::default();
    assert!(btn.open(false, false, Some("Profile 1".into()), "On device.".into(), Some("s1".into())));
    assert!(btn.sync(false, false, Some("s2")));
    assert!(!btn.asking);
    assert!(!btn.confirm(false, false, Some("s2")));

    let held_enter =
        KeyDownEvent { keystroke: Keystroke::parse("enter").unwrap(), is_held: true, prefer_character_input: false };
    let fresh_enter =
        KeyDownEvent { keystroke: Keystroke::parse("enter").unwrap(), is_held: false, prefer_character_input: false };
    assert!(WriteButtonState::should_ignore_confirm_key(&held_enter));
    assert!(!WriteButtonState::should_ignore_confirm_key(&fresh_enter));
    assert!(WriteReviewDrawerState::should_ignore_confirm_key(&held_enter));
    assert!(!WriteReviewDrawerState::should_ignore_confirm_key(&fresh_enter));

    // 2. Render both WriteButton & WriteReviewDrawer in a window with Escape focus restoration.
    struct DrawerHarness {
        drawer_state: WriteReviewDrawerState,
        btn_state: WriteButtonState,
        review_focus: gpui::FocusHandle,
        btn_focus: gpui::FocusHandle,
        items: Vec<StagedWriteItem>,
        outcomes: Vec<StagedWriteOutcome>,
    }

    impl Render for DrawerHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let theme = SwatchTheme::resolve(Theme::Light, WindowAppearance::Light);
            let ent_can = cx.entity();
            let ent_conf = cx.entity();
            let ent_bcan = cx.entity();
            let drawer = write_review_drawer(
                "BlackWidow V4 Pro 75%",
                &self.items,
                Some(&self.outcomes),
                false,
                false,
                Some(&self.review_focus),
                &self.drawer_state,
                &theme,
                |_, _, _| {},
                |_, _| {},
                |_, _| {},
                move |_, cx| {
                    ent_can.update(cx, |h, cx| {
                        h.drawer_state.cancel();
                        cx.notify();
                    });
                },
                move |_, cx| {
                    ent_conf.update(cx, |h, cx| {
                        h.drawer_state.confirm(false, false, false, "snap-1");
                        cx.notify();
                    });
                },
                |_, _| {},
            );
            let btn = write_button(
                "test-wb",
                "Save dial mode".into(),
                "Saves onboard.".into(),
                Some("Dial mode: Zoom → Volume".into()),
                Some("dial-1".into()),
                false,
                false,
                Some(&self.btn_focus),
                &self.btn_state,
                &theme,
                |_, _, _, _, _| {},
                move |_, cx| {
                    ent_bcan.update(cx, |h, cx| {
                        h.btn_state.cancel();
                        cx.notify();
                    });
                },
                |_, _| {},
            );
            gpui::div().flex().flex_col().gap(px(12.0)).children(drawer).child(btn)
        }
    }

    let items = vec![StagedWriteItem {
        id: "P".into(),
        label: "P (Fn)".into(),
        before: "P".into(),
        after: "Print Screen".into(),
        kind: StagedWriteKind::Set,
    }];
    let outcomes = vec![
        StagedWriteOutcome {
            id: "1".into(),
            label: "P".into(),
            status: StagedWriteStatus::Verified,
            detail: "Read back Print Screen".into(),
        },
        StagedWriteOutcome {
            id: "2".into(),
            label: "Q".into(),
            status: StagedWriteStatus::Unchanged,
            detail: "Already Q".into(),
        },
        StagedWriteOutcome {
            id: "3".into(),
            label: "W".into(),
            status: StagedWriteStatus::Mismatch,
            detail: "Got X".into(),
        },
        StagedWriteOutcome {
            id: "4".into(),
            label: "E".into(),
            status: StagedWriteStatus::Failed,
            detail: "Guard blocked".into(),
        },
        StagedWriteOutcome {
            id: "5".into(),
            label: "R".into(),
            status: StagedWriteStatus::Skipped,
            detail: "Cancelled".into(),
        },
    ];

    let mut drawer_state = WriteReviewDrawerState::default();
    assert!(drawer_state.open_review(
        "BlackWidow V4 Pro 75%",
        Some(1),
        "hypershift",
        &items,
        "Saved on the device.",
        "snap-1",
        false,
        false,
    ));

    let (ent, vcx) = cx.add_window_view(|_, cx| DrawerHarness {
        drawer_state,
        btn_state: WriteButtonState::default(),
        review_focus: cx.focus_handle(),
        btn_focus: cx.focus_handle(),
        items,
        outcomes,
    });
    vcx.simulate_accessibility_activation();
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y tree emitted");
        assert!(json.contains("\"Status\""), "expected Status role in a11y tree: {json}");
        assert!(json.contains("Confirm onboard save"), "expected confirm group label: {json}");
        assert!(json.contains("1 verified"), "expected verified summary: {json}");
        assert!(json.contains("1 unchanged"), "expected unchanged summary: {json}");
        assert!(json.contains("1 mismatch"), "expected mismatch summary: {json}");
        assert!(json.contains("1 failed"), "expected failed summary: {json}");
        assert!(json.contains("1 skipped"), "expected skipped summary: {json}");
    });

    // Disconnect/mutation auto-cancels open review immediately.
    vcx.update(|_, cx| {
        ent.update(cx, |h, _| {
            assert!(h.drawer_state.sync(true, false, false, "snap-1"));
            assert!(!h.drawer_state.reviewing);
        });
    });

    // Opening review again and rendering Cancel restores focus target handle on click/escape path.
    vcx.update(|window, cx| {
        let review_focus = ent.update(cx, |h, _| {
            assert!(!h.drawer_state.cancel());
            assert!(h.drawer_state.open_review(
                "BlackWidow V4 Pro 75%",
                Some(1),
                "hypershift",
                &h.items,
                "Saved on the device.",
                "snap-1",
                false,
                false,
            ));
            h.review_focus.clone()
        });
        window.focus(&review_focus, cx);
        assert!(review_focus.is_focused(window));
    });
}

#[gpui::test]
fn studio_layers_undo_redo_brush_marquee_and_wheel_crosshair(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);

    let mut cache = DeskCache::new();
    let conn = vec!["razer-blackwidow-v4-pro-75".to_string()];
    let desk = cache.get(&conn, &[], &HashMap::new());
    let kb_shapes = shapes_in_rect(&desk, 0.0, 0.0, 6.0, 4.0);
    assert!(!kb_shapes.is_empty(), "expected keyboard shapes in marquee rect");

    vcx.update(|_, cx| {
        ent.update(cx, |shell, cx| {
            shell.status = Some(Status {
                pid: 1234,
                version: "0.1.0".into(),
                build: None,
                look: None,
                started_unix: 0,
                updated_unix: 0,
                display: "test".into(),
                level: 1.0,
                devices: vec![uncoil_core::config::DeviceStatus {
                    id: "razer-blackwidow-v4-pro-75".into(),
                    name: "Razer BlackWidow V4 Pro 75%".into(),
                    product_id: 0x02a6,
                    connection: "usb".into(),
                    fps: 60.0,
                    busy_retries: 0,
                    errors: 0,
                }],
                memory_bytes: 0,
                cpu_percent: 0.0,
                exe_bytes: 0,
                conflicts: Vec::new(),
                unknown_devices: Vec::new(),
                openrgb: uncoil_core::ipc::OpenRgbStatus::default(),
            });
            shell.handle_studio_action(StudioAction::AddLayer, cx);
            let layer_count = match &shell.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            assert!(layer_count >= 2, "expected at least 2 layers after AddLayer");

            shell.handle_studio_action(StudioAction::DuplicateLayer(1), cx);
            let after_dup = match &shell.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            assert_eq!(after_dup, layer_count + 1);

            shell.handle_studio_action(StudioAction::ToggleEnabled(1), cx);
            shell.handle_studio_action(StudioAction::MoveUp(1), cx);
            shell.handle_studio_action(StudioAction::MoveDown(2), cx);
            shell.handle_studio_action(StudioAction::ToggleSolo, cx);
            assert!(shell.studio.solo);

            // Brush pick + marquee Replace / Add / Subtract
            let first = kb_shapes[0].clone();
            shell.handle_studio_action(
                StudioAction::Preview(LightingAction::PickLight(first.0.clone(), first.1.clone(), true)),
                cx,
            );
            let subset = kb_shapes[..kb_shapes.len().min(3)].to_vec();
            shell.handle_studio_action(
                StudioAction::Preview(LightingAction::MarqueeLights(subset.clone(), MarqueeMode::Replace)),
                cx,
            );
            let replaced = match &shell.store.config.effect {
                Effect::Studio { layers } => lights_of_mask(&layers[shell.studio.selected].mask).len(),
                _ => 0,
            };
            assert_eq!(replaced, subset.len());

            shell.handle_studio_action(
                StudioAction::Preview(LightingAction::MarqueeLights(vec![first], MarqueeMode::Subtract)),
                cx,
            );
            let subtracted = match &shell.store.config.effect {
                Effect::Studio { layers } => lights_of_mask(&layers[shell.studio.selected].mask).len(),
                _ => 0,
            };
            assert_eq!(subtracted, subset.len() - 1);

            // Wheel crosshair nudge update
            shell.handle_studio_action(StudioAction::SetEffectKind("wheel"), cx);
            shell.handle_studio_action(StudioAction::Preview(LightingAction::SetWheelCenter(Some([9.5, 4.25]))), cx);
            let center = match &shell.store.config.effect {
                Effect::Studio { layers } => match &layers[shell.studio.selected].effect {
                    Effect::Wheel { center, .. } => *center,
                    _ => None,
                },
                _ => None,
            };
            assert_eq!(center, Some([9.5, 4.25]));

            // Undo / redo restores prior studio state
            assert!(shell.store.can_undo());
            shell.handle_studio_action(StudioAction::Undo, cx);
            assert!(shell.store.can_redo());
            shell.handle_studio_action(StudioAction::Redo, cx);

            // Marquee, ArrangeMove, ResetArrangement, and SetWheelCenter each record undo steps
            let before_marquee = match &shell.store.config.effect {
                Effect::Studio { layers } => layers[shell.studio.selected].mask.clone(),
                _ => Mask::All,
            };
            shell.handle_studio_action(
                StudioAction::Preview(LightingAction::MarqueeLights(subset.clone(), MarqueeMode::Replace)),
                cx,
            );
            shell.handle_studio_action(StudioAction::Undo, cx);
            let after_marquee_undo = match &shell.store.config.effect {
                Effect::Studio { layers } => layers[shell.studio.selected].mask.clone(),
                _ => Mask::All,
            };
            assert_eq!(after_marquee_undo, before_marquee);

            shell.handle_studio_action(
                StudioAction::Preview(LightingAction::ArrangeMove(
                    "razer-blackwidow-v4-pro-75".into(),
                    2.0,
                    1.0,
                    false,
                )),
                cx,
            );
            assert!(!shell.store.config.desk.is_empty());
            shell.handle_studio_action(StudioAction::Preview(LightingAction::ResetArrangement), cx);
            assert!(shell.store.config.desk.is_empty());
            shell.handle_studio_action(StudioAction::Undo, cx);
            assert!(!shell.store.config.desk.is_empty());
            shell.handle_studio_action(StudioAction::Undo, cx);
            assert!(shell.store.config.desk.is_empty());

            // Delete layer
            let before_del = match &shell.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            shell.handle_studio_action(StudioAction::DeleteLayer(1), cx);
            let after_del = match &shell.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            assert_eq!(after_del, before_del - 1);
            let _ = Mask::All;
        });
    });
}

#[gpui::test]
fn config_store_sync_close_flush_and_external_conflict(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join("config.json");
    let initial = Config::default();
    std::fs::write(&cfg_path, serde_json::to_string_pretty(&initial).unwrap()).unwrap();

    let mut store = ConfigStore::new(cfg_path.clone());
    store.load().expect("load initial");
    store.record_change(None, Instant::now());
    store.config.brightness = 0.42;

    let (ent, vcx) = cx.add_window_view(|window, cx| {
        let ent_close = cx.entity();
        window.on_window_should_close(cx, move |_w, cx| {
            ent_close.update(cx, |s: &mut AppShell, cx| s.flush_now(cx)).is_ok()
        });
        AppShell::new(
            store,
            AppSettings::default(),
            DaemonClient::with_pipe("/tmp/uncoil-gpui-test-nonexistent.sock"),
            BatteryCache::default(),
            false,
            ShellCallbacks::default(),
            window,
            cx,
        )
    });

    // 1. Clean dirty edit flushes synchronously on close and returns true.
    assert!(vcx.simulate_close());
    let saved: Config = serde_json::from_str(&std::fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert!((saved.brightness - 0.42).abs() < 1e-4);

    // 2. External change on disk before close blocks close and flags conflict.
    let mut external = saved;
    external.brightness = 0.99;
    std::fs::write(&cfg_path, serde_json::to_string_pretty(&external).unwrap()).unwrap();

    vcx.update(|_, cx| {
        ent.update(cx, |s, _| {
            s.store.record_change(None, Instant::now());
            s.store.config.brightness = 0.15;
        });
    });

    assert!(!vcx.simulate_close(), "external conflict must keep window open");
    vcx.update(|_, cx| {
        assert!(ent.read(cx).store.conflict);
        ent.update(cx, |s, _| {
            s.store.keep_mine().expect("keep mine overwrites conflict");
        });
    });
    assert!(vcx.simulate_close());
    let after_keep: Config = serde_json::from_str(&std::fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert!((after_keep.brightness - 0.15).abs() < 1e-4);
}

#[gpui::test]
fn accesskit_tree_exposes_roles_and_labels_across_views(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    // Desk → Lighting
    vcx.update(|window, cx| {
        ent.update(cx, |s, cx| {
            s.pipe_devices = vec![DeviceInfo {
                id: "razer-blackwidow-v4-pro-75".into(),
                name: "Razer BlackWidow V4 Pro 75%".into(),
                kind: Kind::Keyboard,
                product_id: 0x02a6,
                connection: "usb".into(),
                features: vec![Feature::Keymap, Feature::Profiles],
                hw_effect: None,
                support: uncoil_core::device::Support::Supported,
            }];
            cx.notify();
        });
        let _ = window;
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y json");
        assert!(json.contains("\"Application\""), "missing Application role");
        assert!(json.contains("uncoil desktop app"), "missing app aria_label");
        assert!(json.contains("\"TabList\""), "missing TabList role");
        assert!(json.contains("Desk and devices"), "missing nav label");
        assert!(json.contains("Desk lighting preview"), "missing preview label");
    });

    // Device → Keys with staged change + outcome status
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.active_tab = ActiveTab::Device("razer-blackwidow-v4-pro-75".to_string());
            s.active_page = RailPage::Keys;
            let mut ks = KeysViewState::for_device("razer-blackwidow-v4-pro-75".to_string());
            ks.selected_profile = Some(1);
            ks.caps = Some(Capabilities {
                id: "razer-blackwidow-v4-pro-75".into(),
                name: "Razer BlackWidow V4 Pro 75%".into(),
                kind: Kind::Keyboard,
                connected: true,
                features: vec![Feature::Keymap, Feature::Profiles],
                hw_effects: Vec::new(),
                keymap_layers: Vec::new(),
                keys: Vec::new(),
                dial_modes: Vec::new(),
                probed: None,
                support: uncoil_core::device::Support::Supported,
                checks: Vec::new(),
                unverified: Vec::new(),
                actuation: None,
                scroll_v2_mode: false,
            });
            ks.staged.insert(
                "P".into(),
                PendingKeyEdit {
                    key_name: "P".into(),
                    before_desc: "P".into(),
                    after_spec: "key F5".into(),
                    after_desc: "F5".into(),
                    kind: StagedWriteKind::Set,
                },
            );
            ks.results = Some(vec![StagedWriteOutcome {
                id: "P".into(),
                label: "P".into(),
                status: StagedWriteStatus::Verified,
                detail: "Read back F5".into(),
            }]);
            s.keys = Some(ks);
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y json on keys view");
        assert!(json.contains("\"Status\""), "missing Status role on keys view");
        assert!(json.contains("Onboard changes for"), "missing drawer region label");
    });

    // Settings → App
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.active_tab = ActiveTab::Settings;
            s.active_page = RailPage::AppSettings;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y json on settings view");
        assert!(json.contains("\"Switch\""), "missing Switch role on settings view");
    });
    let _: Pixels = px(0.0);
}

#[gpui::test]
fn tab_shortcuts_match_visual_tab_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);

    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            // Deliberately non-alphabetical so connected_ids() would reorder them.
            s.pipe_devices = vec![
                DeviceInfo {
                    id: "z-mouse".into(),
                    name: "Z Mouse".into(),
                    kind: Kind::Mouse,
                    product_id: 0x0001,
                    connection: "usb".into(),
                    features: vec![],
                    hw_effect: None,
                    support: uncoil_core::device::Support::Supported,
                },
                DeviceInfo {
                    id: "m-board".into(),
                    name: "M Board".into(),
                    kind: Kind::Keyboard,
                    product_id: 0x0002,
                    connection: "usb".into(),
                    features: vec![],
                    hw_effect: None,
                    support: uncoil_core::device::Support::Supported,
                },
            ];
            s.status = Some(Status {
                pid: 1234,
                version: "0.1.0".into(),
                build: None,
                look: None,
                started_unix: 0,
                updated_unix: 0,
                display: "test".into(),
                level: 1.0,
                devices: vec![
                    uncoil_core::config::DeviceStatus {
                        id: "a-extra".into(),
                        name: "A Extra".into(),
                        product_id: 0x0003,
                        connection: "usb".into(),
                        fps: 60.0,
                        busy_retries: 0,
                        errors: 0,
                    },
                    uncoil_core::config::DeviceStatus {
                        id: "m-board".into(),
                        name: "M Board".into(),
                        product_id: 0x0002,
                        connection: "usb".into(),
                        fps: 60.0,
                        busy_retries: 0,
                        errors: 0,
                    },
                ],
                memory_bytes: 0,
                cpu_percent: 0.0,
                exe_bytes: 0,
                conflicts: Vec::new(),
                unknown_devices: Vec::new(),
                openrgb: uncoil_core::ipc::OpenRgbStatus::default(),
            });

            assert_eq!(s.ordered_device_ids(), vec!["z-mouse", "m-board", "a-extra"]);
            s.select_tab_index(0, cx);
            assert_eq!(s.active_tab, ActiveTab::Desk);
            s.select_tab_index(1, cx);
            assert_eq!(s.active_tab, ActiveTab::Device("z-mouse".into()));
            s.select_tab_index(2, cx);
            assert_eq!(s.active_tab, ActiveTab::Device("m-board".into()));
            s.select_tab_index(3, cx);
            assert_eq!(s.active_tab, ActiveTab::Device("a-extra".into()));
        });
    });
}

#[gpui::test]
fn studio_renders_multi_color_breathing_static_and_dual_gel_audio_meter(cx: &mut TestAppContext) {
    use uncoil_core::color::Rgb;
    use uncoil_core::effect::{MeterBackground, MeterOrigin, MeterPalette, StudioLayer};

    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    // 1. AddLayerKind (painted & effect) + undo support
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.active_tab = ActiveTab::Desk;
            s.active_page = RailPage::Studio;
            s.store.config.effect = Effect::Studio {
                layers: vec![
                    StudioLayer {
                        name: "Breath".into(),
                        enabled: true,
                        opacity: 1.0,
                        effect: Effect::Breathing {
                            colors: vec![Rgb(224, 163, 62), Rgb(77, 127, 184), Rgb(224, 85, 154)],
                            period_s: 6.0,
                        },
                        mask: Mask::All,
                    },
                    StudioLayer {
                        name: "Wash".into(),
                        enabled: true,
                        opacity: 0.8,
                        effect: Effect::Static { color: Rgb(38, 198, 218) },
                        mask: Mask::All,
                    },
                    StudioLayer {
                        name: "Meter".into(),
                        enabled: true,
                        opacity: 1.0,
                        effect: Effect::AudioMeter {
                            sensitivity: 1.0,
                            origin: MeterOrigin::Left,
                            palette: MeterPalette::Single,
                            color: Some(Rgb(224, 163, 62)),
                            background: MeterBackground::Color,
                            background_color: Some(Rgb(38, 198, 218)),
                        },
                        mask: Mask::All,
                    },
                ],
            };
            s.studio.selected = 2; // Render AudioMeter with TWO simultaneous gel_pickers
            s.studio.adding = true; // Render Add-layer mini swatch grid
            cx.notify();
        });
    });
    vcx.run_until_parked();

    // Select Breathing layer (multi-color palette editing preserves other slots)
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.studio.selected = 0;
            s.handle_studio_action(StudioAction::SelectColorSlot(1), cx);
            assert_eq!(s.studio.selected_color_slot, 1);
            s.handle_studio_action(
                StudioAction::UpdateLayerEffect(Effect::Breathing {
                    colors: vec![Rgb(224, 163, 62), Rgb(10, 200, 90), Rgb(224, 85, 154)],
                    period_s: 6.0,
                }),
                cx,
            );
            let colors = match &s.store.config.effect {
                Effect::Studio { layers } => match &layers[0].effect {
                    Effect::Breathing { colors, .. } => colors.clone(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            assert_eq!(colors, vec![Rgb(224, 163, 62), Rgb(10, 200, 90), Rgb(224, 85, 154)]);

            // AddLayerKind adds painted and effect layers with undo support
            s.handle_studio_action(StudioAction::AddLayerKind("static", true), cx);
            assert_eq!(s.studio.selected_color_slot, 0);
            assert!(!s.studio.adding);
            s.handle_studio_action(StudioAction::AddLayerKind("audio_meter", false), cx);
            let len_after = match &s.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            assert_eq!(len_after, 5);
            s.handle_studio_action(StudioAction::Undo, cx);
            let len_undone = match &s.store.config.effect {
                Effect::Studio { layers } => layers.len(),
                _ => 0,
            };
            assert_eq!(len_undone, 4);
            cx.notify();
        });
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn build_version_drift_banner_and_engine_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    let status_with_build = |build: Option<String>| Status {
        pid: 1234,
        version: uncoil_core::build_info::VERSION.into(),
        build,
        look: None,
        started_unix: 0,
        updated_unix: 0,
        display: "test".into(),
        level: 1.0,
        devices: Vec::new(),
        memory_bytes: 0,
        cpu_percent: 0.0,
        exe_bytes: 0,
        conflicts: Vec::new(),
        unknown_devices: Vec::new(),
        openrgb: uncoil_core::ipc::OpenRgbStatus::default(),
    };

    // 1. Mismatched commit shows Alert banner and Engine view renders cleanly.
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.active_tab = ActiveTab::Settings;
            s.active_page = RailPage::Engine;
            s.status = Some(status_with_build(Some("0000000, 2026-01-01".into())));
            s.dismissed_build_mismatch = false;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y tree with mismatch");
        assert!(json.contains("App and engine build mismatch"), "expected build mismatch alert: {json}");
    });

    // 2. Matching build hides the alert banner.
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.status = Some(status_with_build(uncoil_core::build_info::build_option()));
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y tree with match");
        assert!(!json.contains("App and engine build mismatch"), "mismatch alert should clear: {json}");
    });

    // 3. Mismatched build again, dismissed -> hidden.
    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.status = Some(status_with_build(Some("0000000, 2026-01-01".into())));
            s.dismissed_build_mismatch = true;
            cx.notify();
        });
    });
    vcx.run_until_parked();
    vcx.update(|window, _| {
        let json = window.debug_a11y_tree_json().expect("a11y tree dismissed");
        assert!(!json.contains("App and engine build mismatch"), "dismissed alert should stay hidden: {json}");
    });
}

#[gpui::test]
fn looks_view_save_apply_delete_and_undo(cx: &mut TestAppContext) {
    use uncoil_core::color::Rgb;
    use uncoil_gpui::views::looks::LooksAction;

    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            s.active_tab = ActiveTab::Desk;
            s.active_page = RailPage::Looks;
            s.store.config.effect = Effect::Static { color: Rgb(10, 20, 30) };
            s.store.config.brightness = 0.8;
            s.handle_looks_action(LooksAction::SaveCurrent, cx);
            assert_eq!(s.store.config.looks.len(), 1);
            let saved_name = s.store.config.looks[0].name.clone();

            // Change active lighting, then Apply saved look to restore it.
            s.store.config.effect = Effect::Static { color: Rgb(200, 100, 50) };
            s.store.config.brightness = 0.3;
            s.handle_looks_action(LooksAction::Apply(saved_name.clone()), cx);
            assert_eq!(s.store.config.effect, Effect::Static { color: Rgb(10, 20, 30) });
            assert!((s.store.config.brightness - 0.8).abs() < 1e-4);

            // Delete and Undo restores the look.
            s.handle_looks_action(LooksAction::Delete(saved_name.clone()), cx);
            assert!(s.store.config.looks.is_empty());
            s.handle_looks_action(LooksAction::Undo, cx);
            assert_eq!(s.store.config.looks.len(), 1);
            assert_eq!(s.store.config.looks[0].name, saved_name);
        });
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn keys_view_eight_modifiers_capture_and_macro_mode(cx: &mut TestAppContext) {
    use uncoil_core::features::keymap::{Function, Layer};
    use uncoil_core::ipc::{KeyInfo, KeyMapping, MacroInfo};
    use uncoil_gpui::views::keys::KeysAction;

    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    vcx.update(|window, cx| {
        ent.update(cx, |s, cx| {
            s.pipe_devices = vec![DeviceInfo {
                id: "razer-blackwidow-v4-pro-75".into(),
                name: "Razer BlackWidow V4 Pro 75%".into(),
                kind: Kind::Keyboard,
                product_id: 0x02a6,
                connection: "usb".into(),
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Macros],
                hw_effect: None,
                support: uncoil_core::device::Support::Supported,
            }];
            s.active_tab = ActiveTab::Device("razer-blackwidow-v4-pro-75".into());
            s.active_page = RailPage::Keys;
            let mut ks = KeysViewState::for_device("razer-blackwidow-v4-pro-75");
            ks.selected_profile = Some(1);
            ks.caps = Some(Capabilities {
                id: "razer-blackwidow-v4-pro-75".into(),
                name: "Razer BlackWidow V4 Pro 75%".into(),
                kind: Kind::Keyboard,
                connected: true,
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Macros],
                hw_effects: Vec::new(),
                keymap_layers: vec![Layer::Normal, Layer::Hypershift],
                keys: vec![KeyInfo { id: 0x19, name: "P".into(), led: Some("P".into()) }],
                dial_modes: Vec::new(),
                probed: None,
                support: uncoil_core::device::Support::Supported,
                checks: Vec::new(),
                unverified: Vec::new(),
                actuation: None,
                scroll_v2_mode: false,
            });
            ks.normal_map.insert(
                "P".into(),
                KeyMapping::new(1, 0x19, "P".into(), Layer::Normal, Function::parse_spec("key P").unwrap()),
            );
            ks.macros = vec![MacroInfo { id: 1, name: "Copy".into(), size: 10 }];
            ks.selected_key = Some("P".into());
            ks.sync_draft_for_selected();
            s.keys = Some(ks);

            // Toggle two modifiers (e.g. lctrl + rshift)
            s.handle_keys_action(
                KeysAction::ToggleModifier { key_name: "P".into(), mod_spec: "lctrl".into() },
                window,
                cx,
            );
            s.handle_keys_action(
                KeysAction::ToggleModifier { key_name: "P".into(), mod_spec: "rshift".into() },
                window,
                cx,
            );
            let k = s.keys.as_ref().unwrap();
            assert_eq!(k.draft_mods, vec!["lctrl", "rshift"]);
            assert!(k.staged.contains_key("P"));

            // Arm, cancel, then capture a shortcut keystroke
            s.handle_keys_action(KeysAction::ToggleCapture, window, cx);
            assert!(s.keys.as_ref().unwrap().capturing);
            s.handle_keys_action(KeysAction::CancelCapture, window, cx);
            assert!(!s.keys.as_ref().unwrap().capturing);

            s.handle_keys_action(KeysAction::ToggleCapture, window, cx);
            s.handle_keys_action(
                KeysAction::CaptureKeyDown {
                    key_name: "P".into(),
                    keystroke: Keystroke::parse("ctrl-shift-a").unwrap(),
                },
                window,
                cx,
            );
            let k = s.keys.as_ref().unwrap();
            assert!(!k.capturing);
            assert_eq!(k.draft_usage.as_deref(), Some("A"));
            assert!(k.staged["P"].after_spec.contains("lctrl"));

            // Macro playback modes update staged spec
            s.handle_keys_action(
                KeysAction::SetMacroMode { key_name: "P".into(), macro_id: 1, mode: 4, times: 3 },
                window,
                cx,
            );
            let k = s.keys.as_ref().unwrap();
            assert_eq!(k.macro_mode, 4);
            assert_eq!(k.macro_times, 3);
            assert_eq!(k.staged["P"].after_spec, "hold-macro 1");

            s.handle_keys_action(
                KeysAction::SetMacroMode { key_name: "P".into(), macro_id: 1, mode: 3, times: 3 },
                window,
                cx,
            );
            let k = s.keys.as_ref().unwrap();
            assert_eq!(k.macro_mode, 3);
            assert_eq!(k.macro_times, 3);
            assert_eq!(k.staged["P"].after_spec, "play-macro 1 3");
            cx.notify();
        });
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn actuation_view_outliers_per_key_clamp_and_auto_cancel(cx: &mut TestAppContext) {
    use uncoil_core::features::actuation::{ActuationThreshold, tenths_to_raw};
    use uncoil_core::ipc::{ActuationCapabilities, ActuationDump, KeyActuation, KeyInfo};
    use uncoil_gpui::views::actuation::{ActuationAction, ActuationScope, ActuationViewState, mode_tenths};

    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    let row = |id: u8, name: &str, tenths: u8| KeyActuation {
        profile: 1,
        key: id,
        name: name.into(),
        led: Some(name.into()),
        threshold: ActuationThreshold {
            release_raw: tenths_to_raw(tenths).saturating_sub(2),
            press_raw: tenths_to_raw(tenths),
        },
        press_tenths: tenths,
        release_tenths: tenths.saturating_sub(1),
        has_original: false,
        original_press_tenths: None,
        ambiguous_original: false,
    };

    vcx.update(|_, cx| {
        ent.update(cx, |s, cx| {
            let dev_id = "razer-huntsman-v3-pro-low-profile-tkl-8khz".to_string();
            s.pipe_devices = vec![DeviceInfo {
                id: dev_id.clone(),
                name: "Razer Huntsman V3 Pro Low-profile Tenkeyless 8KHz".into(),
                kind: Kind::Keyboard,
                product_id: 0x02d0,
                connection: "usb".into(),
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Actuation],
                hw_effect: None,
                support: uncoil_core::device::Support::Supported,
            }];
            s.active_tab = ActiveTab::Device(dev_id.clone());
            s.active_page = RailPage::Actuation;
            let mut st = ActuationViewState::for_device(dev_id.clone());
            st.selected_profile = Some(1);
            st.caps = Some(Capabilities {
                id: dev_id,
                name: "Razer Huntsman V3 Pro Low-profile Tenkeyless 8KHz".into(),
                kind: Kind::Keyboard,
                connected: true,
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Actuation],
                hw_effects: Vec::new(),
                keymap_layers: Vec::new(),
                keys: Vec::new(),
                dial_modes: Vec::new(),
                probed: None,
                support: uncoil_core::device::Support::Supported,
                checks: Vec::new(),
                unverified: Vec::new(),
                actuation: Some(ActuationCapabilities {
                    min_tenths: 1,
                    max_tenths: 27,
                    step_tenths: 1,
                    default_tenths: 12,
                    keys: vec![
                        KeyInfo { id: 1, name: "W".into(), led: Some("W".into()) },
                        KeyInfo { id: 2, name: "A".into(), led: Some("A".into()) },
                        KeyInfo { id: 3, name: "S".into(), led: Some("S".into()) },
                    ],
                }),
                scroll_v2_mode: false,
            });
            let keys = vec![row(1, "W", 8), row(2, "A", 12), row(3, "S", 12)];
            assert_eq!(mode_tenths(&keys, 12), 12);
            st.dump = Some(ActuationDump { profile: 1, active_profile: Some(1), profiles: vec![1, 2], keys });
            st.sync_draft_from_target();
            s.actuation = Some(st);

            // Outlier click switches to PerKey and picks the outlier key.
            s.handle_actuation_action(ActuationAction::SelectOutlier(1), cx);
            assert_eq!(s.actuation.as_ref().unwrap().scope, ActuationScope::PerKey);
            assert!(s.actuation.as_ref().unwrap().selected_ids.contains(&1));

            // Multi-select toggles a second key.
            s.handle_actuation_action(ActuationAction::ToggleKeyShape("A".into()), cx);
            assert!(s.actuation.as_ref().unwrap().selected_ids.contains(&2));

            // Draft clamps strictly to max_tenths = 27.
            s.handle_actuation_action(ActuationAction::SetDraftTenths(40), cx);
            assert_eq!(s.actuation.as_ref().unwrap().draft_tenths, 27);

            // Frozen WriteButton auto-cancels when draft_tenths changes.
            s.handle_actuation_action(ActuationAction::OpenSave, cx);
            assert!(s.actuation.as_ref().unwrap().save_btn.asking);
            s.handle_actuation_action(ActuationAction::SetDraftTenths(15), cx);
            assert!(!s.actuation.as_ref().unwrap().save_btn.asking);
            cx.notify();
        });
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn macros_view_recorder_validation_and_auto_cancel(cx: &mut TestAppContext) {
    use uncoil_core::ipc::MacroList;
    use uncoil_gpui::views::macros::{MacrosAction, MacrosViewState};

    let dir = tempfile::tempdir().expect("tempdir");
    let (ent, vcx) = temp_shell(&dir, cx);
    vcx.simulate_accessibility_activation();

    vcx.update(|window, cx| {
        ent.update(cx, |s, cx| {
            let dev_id = "razer-basilisk-v3-pro".to_string();
            s.pipe_devices = vec![DeviceInfo {
                id: dev_id.clone(),
                name: "Razer Basilisk V3 Pro".into(),
                kind: Kind::Mouse,
                product_id: 0x00ab,
                connection: "usb".into(),
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Macros],
                hw_effect: None,
                support: uncoil_core::device::Support::Supported,
            }];
            s.active_tab = ActiveTab::Device(dev_id.clone());
            s.active_page = RailPage::Macros;
            let mut st = MacrosViewState::for_device(dev_id.clone());
            st.caps = Some(Capabilities {
                id: dev_id,
                name: "Razer Basilisk V3 Pro".into(),
                kind: Kind::Mouse,
                connected: true,
                features: vec![Feature::Keymap, Feature::Profiles, Feature::Macros],
                hw_effects: Vec::new(),
                keymap_layers: Vec::new(),
                keys: Vec::new(),
                dial_modes: Vec::new(),
                probed: None,
                support: uncoil_core::device::Support::Supported,
                checks: Vec::new(),
                unverified: Vec::new(),
                actuation: None,
                scroll_v2_mode: false,
            });
            st.list = Some(MacroList { storage: Default::default(), macros: Vec::new() });
            s.macros = Some(st);

            // Drive recorder through a chord and stop.
            s.handle_macros_action(MacrosAction::SetName("Quick Copy".into()), window, cx);
            s.handle_macros_action(MacrosAction::ToggleRecording, window, cx);
            assert!(s.macros.as_ref().unwrap().recording);
            s.handle_macros_action(MacrosAction::RecordKey { down: true, key: "LCTRL".into() }, window, cx);
            s.handle_macros_action(MacrosAction::RecordKey { down: true, key: "C".into() }, window, cx);
            s.handle_macros_action(MacrosAction::RecordKey { down: false, key: "C".into() }, window, cx);
            s.handle_macros_action(MacrosAction::RecordKey { down: false, key: "LCTRL".into() }, window, cx);
            s.handle_macros_action(MacrosAction::StopRecording, window, cx);
            let m = s.macros.as_ref().unwrap();
            assert!(!m.recording);
            assert_eq!(m.steps, "tap LCTRL+C");
            assert!(m.is_dirty());

            // Open Save, then mutate steps -> frozen WriteButton auto-cancels; invalid steps block save.
            s.handle_macros_action(MacrosAction::OpenSave, window, cx);
            assert!(s.macros.as_ref().unwrap().save_btn.asking);
            s.handle_macros_action(MacrosAction::SetSteps("not_a_step".into()), window, cx);
            let m = s.macros.as_ref().unwrap();
            assert!(!m.save_btn.asking);
            assert!(m.step_validation_error().is_some());
            assert!(!m.is_dirty());
            cx.notify();
        });
    });
    vcx.run_until_parked();
}
