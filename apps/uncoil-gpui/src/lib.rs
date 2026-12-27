//! Phase 1 GPUI desktop app prototype for `uncoil` (tracks Jaraxal/uncoil#5).
//! Never imports `uncoil-hid` or opens HID devices directly: all hardware access goes through
//! `uncoil_core::ipc::Client` and atomic `config.json` writes.

pub mod art;
pub mod battery;
pub mod canvas;
pub mod components;
pub mod daemon;
pub mod settings;
pub mod shell;
pub mod store;
pub mod theme;
pub mod tray;
pub mod views;
