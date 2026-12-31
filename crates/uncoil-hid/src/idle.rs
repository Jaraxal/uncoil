//! Time since the last user input (keyboard, mouse or other HID event), without hooks, coordinates,
//! key data, or extra permissions. Used to avoid polling awake wireless receivers while the user is active.

use std::time::Duration;

/// Elapsed time since the last user input event, or `None` when the OS cannot report it.
pub fn since_last_input() -> Option<Duration> {
    #[cfg(windows)]
    {
        win::since_last_input()
    }
    #[cfg(target_os = "macos")]
    {
        mac::since_last_input()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// Difference between two 32-bit `GetTickCount` values, handling the 49.7-day wraparound and treating
/// slight negative skew as zero.
#[cfg(any(windows, test))]
fn elapsed_tick_ms(now: u32, last: u32) -> u32 {
    let diff = now.wrapping_sub(last);
    if diff > i32::MAX as u32 {
        0
    } else {
        diff
    }
}

#[cfg(windows)]
mod win {
    use super::elapsed_tick_ms;
    use std::time::Duration;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    pub fn since_last_input() -> Option<Duration> {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        let now = unsafe { GetTickCount() };
        Some(Duration::from_millis(u64::from(elapsed_tick_ms(now, info.dwTime))))
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE: i32 = 1;
    const K_CG_ANY_INPUT_EVENT_TYPE: u32 = u32::MAX;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    }

    pub fn since_last_input() -> Option<Duration> {
        let secs = unsafe {
            CGEventSourceSecondsSinceLastEventType(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE, K_CG_ANY_INPUT_EVENT_TYPE)
        };
        if !secs.is_finite() || secs < 0.0 {
            return None;
        }
        Some(Duration::from_secs_f64(secs.min(f64::from(u32::MAX))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_elapsed_handles_normal_wrap_and_skew() {
        assert_eq!(elapsed_tick_ms(1500, 1000), 500);
        assert_eq!(elapsed_tick_ms(100, u32::MAX - 50), 151);
        assert_eq!(elapsed_tick_ms(1000, 1005), 0);
    }

    #[test]
    fn since_last_input_does_not_panic() {
        let elapsed = since_last_input();
        #[cfg(target_os = "macos")]
        assert!(elapsed.is_some());
        let _ = elapsed;
    }
}
