# uncoil-gpui

Phase 1 standalone GPUI desktop app prototype for evaluating a native UI shell as part of `Jaraxal/uncoil#5`.

`apps/uncoil-gpui` is isolated from the root Cargo workspace (`exclude = ["apps/uncoil-gpui"]` in root [Cargo.toml](../../Cargo.toml)) with its own `Cargo.lock`. It never imports `uncoil-hid` or opens HID devices directly; all device reads and writes go through `uncoil_core::ipc::Client`, and lighting edits write `config.json` atomically.

## Stack

- `gpui = "0.3.0"` and `gpui_platform = { version = "0.3.0", features = ["font-kit", "runtime_shaders"] }`:
  - `font-kit` is required on macOS because `gpui_platform 0.3.0`'s default features omit it, causing `gpui_platform_macos` to fall back to `gpui::NoopTextSystem` and render zero text glyphs.
  - `runtime_shaders` compiles Metal shaders at runtime on macOS so builds succeed even without Xcode's optional Metal Toolchain component; it is a no-op on Windows.
- `tray-icon = "0.29"` (re-exporting `muda` under `tray_icon::menu`), bridged to GPUI's foreground executor via `async-channel = "2"`.
- `single-instance = "0.3"`, `auto-launch = "0.6"`, `open = "5"`, `serde`, `serde_json`, `anyhow`.
- Lightweight Swatch Book controls built directly on `gpui 0.3.0` (no `gpui-tray` or `gpui-component`).

## Prototype Scope

- **Swatch Book shell (`theme.rs`, `settings.rs`, `shell.rs`):** Light, Dark, and constant `.device-finish` tokens, 4 named gels (`yours`, `media`, `light`, `system`), live OS appearance observation, OS reduced-motion detection (`NSWorkspace` on macOS, `SPI_GETCLIENTAREAANIMATION` on Windows) that pauses live previews and zeros transition durations, Oklab mixing, and monitor-aware window sizing.
- **State, undo/redo & IPC (`store.rs`, `daemon.rs`, `battery.rs`):** atomic `config.json` saves with `validate_finite()`, external-edit conflict detection (`Keep mine` / `Reload`), 50-step lighting undo/redo with 500 ms coalescing, 300 ms debounced save + synchronous `flush_now()` on window close and quit, `CodedError`-preserving `DaemonClient` (with `UNCOIL_PIPE` pipe-status fallback for `uncoild --fake`), wireless battery cache and notifications, `sanitize_log_text` home-path redaction, and engine start/restart control.
- **Zero-window tray & lifecycle (`tray.rs`, `main.rs`):** `QuitMode::Explicit`, `--tray` startup with 0 windows open, `close_to_tray`, macOS Dock `on_reopen`, native app menu routing `Cmd/Ctrl+Q` through synchronous close-flush, `TraySignature` menu diffing, 32×32 monochrome macOS template icon, and single-instance guard.
- **Native 60 fps canvas & art (`art/`, `canvas/`):** SVG path parser (`M/L/H/V/C/Q/A/Z`) embedding keyboard/mouse geometry from `apps/uncoil/src/lib/art/`, cached `uncoil_core::layout::Desk`, 60 fps `DeskPreview` (zoom-at-cursor 0.5×–6×, pan, double-click Fit, Play/Pause, Arrange grid-snap dragging, Brush & Marquee selection, draggable Wheel center crosshair, simulated typing & audio level), and 15×5 `EffectSwatch` cards.
- **Views (`views/`):** Desk → Lighting, Desk → Studio, Device → Keys / Buttons (two-step `WriteReviewDrawer` with frozen snapshots, auto-cancel on disconnect/mutation, `Escape` focus restoration, key-repeat suppression, and per-item read-back status badges), Device → Dial & Screen (`WriteButton`), Device → Device Info (collapsed Technical details), Settings → App, and Settings → Engine.

## Build, Format, Lint & Test

```sh
# Format & lint
cargo fmt --manifest-path apps/uncoil-gpui/Cargo.toml --check
cargo clippy --manifest-path apps/uncoil-gpui/Cargo.toml --all-targets -- -D warnings

# Unit tests + headless #[gpui::test] UI tests + real font-system regression test
cargo test --manifest-path apps/uncoil-gpui/Cargo.toml --lib --bins --test gpui_ui --test font_system

# End-to-end integration test against uncoild --fake (no real hardware touched)
cargo build -p uncoild --features fake
cargo test --manifest-path apps/uncoil-gpui/Cargo.toml --test fake_daemon_e2e -- --nocapture

# Release build
cargo build --release --manifest-path apps/uncoil-gpui/Cargo.toml
```

## Running Against `uncoild --fake`

Use a private (`0700`) temporary directory and a short Unix socket path (under 95 bytes on macOS for `sockaddr_un.sun_path`):

```sh
cargo build -p uncoild --features fake
SDIR="$(mktemp -d /tmp/uncoil-gpui-XXXX)"
chmod 0700 "$SDIR"
SOCK="$SDIR/u.sock"

UNCOIL_PIPE="$SOCK" ./target/debug/uncoild --fake &
UNCOIL_PIPE="$SOCK" ./apps/uncoil-gpui/target/release/uncoil-gpui --allow-multiple
```

To test zero-window tray startup and `close_to_tray`:

```sh
UNCOIL_PIPE="$SOCK" ./apps/uncoil-gpui/target/release/uncoil-gpui --allow-multiple --tray
```

Stop both processes and remove `$SDIR` when finished.

## Windows 11 Build & Run

Prerequisites:

- Rust toolchain (MSVC target `x86_64-pc-windows-msvc`).
- Visual Studio C++ Build Tools (or Visual Studio) with the **Windows 10/11 SDK**, which provides `fxc.exe` (for `gpui_renderer_d3d11`'s HLSL shaders) and `rc.exe` (for embedding `apps/uncoil/src-tauri/icons/icon.ico` as Win32 icon resource ID `1`).

PowerShell commands (from the repo root):

```powershell
# Format & lint
cargo fmt --manifest-path apps/uncoil-gpui/Cargo.toml --check
cargo clippy --manifest-path apps/uncoil-gpui/Cargo.toml --all-targets -- -D warnings

# Build fake daemon and run all tests (including DirectWrite font_system and named-pipe fake_daemon_e2e)
cargo build -p uncoild --features fake
cargo test --manifest-path apps/uncoil-gpui/Cargo.toml

# Release builds (matching commit SHA embedded in all binaries)
cargo build --release --manifest-path apps/uncoil-gpui/Cargo.toml
cargo build --release -p uncoild -p uncoil-cli

# Test against uncoild --fake (no hardware touched)
$env:UNCOIL_PIPE = "\\.\pipe\uncoil-fake"
Start-Process .\target\debug\uncoild.exe -ArgumentList "--fake"
.\apps\uncoil-gpui\target\release\uncoil-gpui.exe --allow-multiple
```

Pass `--tray` to start minimized to the Windows notification area.

## Single-Machine Measurements (macOS arm64)

Measured once on this developer machine against `uncoild --fake` (not cross-platform or benchmarked against WebView yet):

| Measurement | Value |
| --- | --- |
| Release binary size (`apps/uncoil-gpui/target/release/uncoil-gpui`) | `7,543,520` bytes (`7.2 MiB`) |
| Resident memory (RSS), normal window mode (~2.5 s after launch) | `97,808 KB` (~`95.5 MiB`) |
| Resident memory (RSS), `--tray` zero-window mode (~2.0 s after launch) | `64,688 KB` (~`63.2 MiB`) |

## Manual Go/No-Go Checklist

Before deciding whether to replace or promote the desktop shell beyond Phase 1:

- **macOS VoiceOver:** Enable VoiceOver (`Cmd+F5`); verify top bar `Desk and devices` tabs, left rail navigation, `Desk lighting preview` group label, Lighting effect swatch cards, Keys diagram roving arrow navigation, `WriteReviewDrawer` two-step confirmation (`Confirm save` / `Cancel` / `Escape` restores focus), `Status` read-back announcement for all outcomes, and Settings switches.
- **Windows NVDA:** Build and launch on Windows against `uncoild --fake`; verify focus order, tab/switch/status roles, `WriteButton` / `WriteReviewDrawer` confirmation and repeat-key guard, tray menu labels (`&` escaping), `SPI_GETCLIENTAREAANIMATION` reduced-motion pause, and close-to-tray behavior.
- **Memory & GPU:** Compare steady-state RSS and GPU memory over 10 minutes (Desk Preview running, paused, minimized, and hidden in tray with 0 windows) on both macOS and Windows, and test closing and reopening the window repeatedly via tray and Dock.
- **Shader compilation (macOS):** Verify Metal frame pacing and cold-start time both with `runtime_shaders` and (where Xcode Metal Toolchain is installed) without it.

## Transitive Normal-Dependency License Audit

Audited `cargo metadata --manifest-path apps/uncoil-gpui/Cargo.toml --format-version 1` walking only normal (`kind = null`) dependency edges from `uncoil-gpui` (excluding dev and build dependencies) against the accepted SPDX list in [scripts/notices/about.toml](../../scripts/notices/about.toml) (`0BSD`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `BSL-1.0`, `CC0-1.0`, `ISC`, `MIT`, `MIT-0`, `MPL-2.0`, `Unicode-3.0`, `Unicode-DFS-2016`, `Zlib`).

| Scope | External normal deps | Missing SPDX | Non-accepted SPDX | Notes |
| --- | --- | --- | --- | --- |
| `aarch64-apple-darwin` | `392` | `0` | `0` | Clean (including `zed-font-kit 0.3.0`, `core-text 21.0.0`, `pathfinder_geometry 0.5.1`, `pathfinder_simd 0.5.7`, `objc2-core-text 0.3.2`, `float-ord 0.3.2`, `lazy_static 1.5.1` — all MIT/Apache-2.0/Zlib) |
| `x86_64-pc-windows-msvc` | `374` | `0` | `0` | Clean |
| All targets (unfiltered graph) | `651` | `0` | `1` | `libfuzzer-sys 0.4.13` (`(MIT OR Apache-2.0) AND NCSA`) via `gpui -> image -> ravif -> rav1e`, gated behind `cfg(fuzzing)` (not active on macOS or Windows builds) |
