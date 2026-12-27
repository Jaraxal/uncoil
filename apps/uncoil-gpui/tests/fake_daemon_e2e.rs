//! End-to-end integration test against the real `uncoild --fake` daemon over a temporary Unix socket.
//! Requires `cargo build -p uncoild --features fake` first (or falls back to skipping if explicitly absent).

use std::path::PathBuf;
use std::process::{Child, Command as ProcCommand, Stdio};
use std::time::{Duration, Instant};
use uncoil_core::features::keymap::{Function, Layer};
use uncoil_core::ipc::{
    self, Capabilities, CapabilitiesArgs, Command, DeviceInfo, FeatureCheck, KeyMapping, KeySetArgs, LayerArgs,
    WriteResult,
};
use uncoil_gpui::daemon::DaemonClient;

struct FakeDaemonGuard {
    child: Child,
    dir: PathBuf,
}

impl Drop for FakeDaemonGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn uncoild_binary() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.join("../../target/debug/uncoild")
}

#[cfg(unix)]
#[test]
fn fake_daemon_round_trips_safety_gates_and_verified_writes() {
    use std::os::unix::fs::PermissionsExt;

    let bin = uncoild_binary();
    assert!(
        bin.is_file(),
        "expected compiled fake daemon at {} — run `cargo build -p uncoild --features fake` first",
        bin.display()
    );

    // Keep socket path well under macOS sockaddr_un.sun_path limit (95 bytes).
    let dir = PathBuf::from(format!("/tmp/ug-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp socket dir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("chmod 0700");
    let sock = dir.join("u.sock");
    let sock_str = sock.to_string_lossy().into_owned();
    assert!(sock_str.len() < 95, "socket path too long: {}", sock_str.len());

    let child = ProcCommand::new(&bin)
        .arg("--fake")
        .env("UNCOIL_PIPE", &sock_str)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn uncoild --fake");
    let _guard = FakeDaemonGuard { child, dir: dir.clone() };

    let client = DaemonClient::with_pipe(&sock_str);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ready = false;
    while Instant::now() < deadline {
        if client.read_status_blocking().is_some() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "uncoild --fake did not become ready on {sock_str}");

    // 1. status & conflicts / unknown device
    let status = client.read_status_blocking().expect("status");
    assert!(!status.conflicts.is_empty(), "fake daemon reports simulated conflict");
    assert!(!status.unknown_devices.is_empty(), "fake daemon reports simulated unknown device");

    // 2. devices
    let devices: Vec<DeviceInfo> = client.call_blocking(None, &Command::Devices).expect("devices");
    assert!(devices.iter().any(|d| d.id == "razer-blackwidow-v4-pro-75"));
    assert!(devices.iter().any(|d| d.id == "razer-basilisk-v3-pro"));
    assert!(devices.iter().any(|d| d.id == "razer-deathadder-v3-pro"));

    // 3. capabilities (experimental DeathAdder starts untested)
    let da_caps: Capabilities = client
        .call_blocking(Some("deathadder"), &Command::Capabilities(CapabilitiesArgs::default()))
        .expect("deathadder caps");
    assert_eq!(da_caps.support, uncoil_core::device::Support::Experimental);
    assert!(
        da_caps.checks.iter().any(|c| c.state == ipc::CheckState::Untested),
        "experimental checks should start untested"
    );

    // 4. keymap.dump
    let dump: Vec<KeyMapping> = client
        .call_blocking(Some("blackwidow"), &Command::KeymapDump(LayerArgs { layer: Layer::Hypershift, profile: 1 }))
        .expect("keymap.dump");
    assert!(!dump.is_empty(), "blackwidow dump should contain keys");

    // 5. keymap.set WITHOUT write: true is rejected
    let refused = client
        .call_blocking::<WriteResult<KeyMapping>>(
            Some("blackwidow"),
            &Command::KeymapSet(KeySetArgs {
                key: "P".into(),
                layer: Layer::Hypershift,
                profile: 1,
                function: Function::parse_spec("key F5").unwrap(),
                write: false,
            }),
        )
        .unwrap_err();
    assert!(!refused.unreachable);
    assert!(refused.message.contains("write=true"), "unexpected refusal: {}", refused.message);

    // 6. keymap.set WITH write: true succeeds and verifies read-back
    let target_fn = Function::parse_spec("key F5").unwrap();
    let written: WriteResult<KeyMapping> = client
        .call_blocking(
            Some("blackwidow"),
            &Command::KeymapSet(KeySetArgs {
                key: "P".into(),
                layer: Layer::Hypershift,
                profile: 1,
                function: target_fn.clone(),
                write: true,
            }),
        )
        .expect("keymap.set with write: true");
    assert!(written.verified, "read-back should verify");
    assert_eq!(written.after.function, target_fn);

    // 7. left_click_guard on Basilisk
    let guard_err = client
        .call_blocking::<WriteResult<KeyMapping>>(
            Some("basilisk"),
            &Command::KeymapSet(KeySetArgs {
                key: "LEFT_CLICK".into(),
                layer: Layer::Normal,
                profile: 1,
                function: Function::parse_spec("button 2").unwrap(),
                write: true,
            }),
        )
        .unwrap_err();
    assert_eq!(guard_err.code, Some(ipc::codes::LEFT_CLICK_GUARD));

    // 8. experimental device: starts untested (step 3) -> check.run -> passed -> write succeeds & verifies.
    // Note: in `uncoild`, an untested check auto-runs on first write and passes on a healthy fake device;
    // only a failed check returns `codes::CHECK_FAILED`.
    let checks: Vec<FeatureCheck> = client.call_blocking(Some("deathadder"), &Command::CheckRun).expect("check.run");
    assert!(
        checks.iter().filter(|c| c.state != ipc::CheckState::NotNeeded).all(|c| c.state == ipc::CheckState::Passed),
        "expected all checks to pass: {checks:?}"
    );

    let exp_written: WriteResult<KeyMapping> = client
        .call_blocking(
            Some("deathadder"),
            &Command::KeymapSet(KeySetArgs {
                key: "BACK".into(),
                layer: Layer::Normal,
                profile: 1,
                function: Function::parse_spec("button 5").unwrap(),
                write: true,
            }),
        )
        .expect("deathadder write after check passed");
    assert!(exp_written.verified);
    assert_eq!(exp_written.after.function, Function::parse_spec("button 5").unwrap());
}
