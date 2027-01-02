//! Wireless device battery cache, threshold tracking, and notification copy.
//! Ported from `apps/uncoil/src-tauri/src/battery.rs`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uncoil_core::features::Feature;
use uncoil_core::features::power::PowerState;
use uncoil_core::ipc::{Command, DeviceInfo};

use crate::daemon::DaemonClient;

/// How often the battery is read once readings are available.
pub const INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Quick initial fetch shortly after launch so tray and tabs show battery levels promptly.
pub const INITIAL_FETCH: Duration = Duration::from_secs(5);
/// Shorter retry when no readings were available.
pub const RETRY_EMPTY: Duration = Duration::from_secs(30);
/// Second, fixed warning threshold.
pub const CRITICAL_PCT: u8 = 10;
/// A level this far above the threshold starts a new cycle even if charging was never seen.
const REARM_MARGIN: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryReading {
    pub id: String,
    pub name: String,
    pub battery_pct: Option<u8>,
    pub charging: Option<bool>,
    pub updated_unix: u64,
}

#[derive(Debug, Default, Clone)]
pub struct BatteryCache {
    readings: Arc<Mutex<HashMap<String, BatteryReading>>>,
}

impl BatteryCache {
    pub fn update(&self, fetched: &[(String, String, PowerState)], now_unix: u64) {
        let Ok(mut map) = self.readings.lock() else { return };
        map.clear();
        for (id, name, p) in fetched {
            map.insert(
                id.clone(),
                BatteryReading {
                    id: id.clone(),
                    name: name.clone(),
                    battery_pct: p.battery_pct,
                    charging: p.charging,
                    updated_unix: now_unix,
                },
            );
        }
    }

    pub fn list(&self) -> Vec<BatteryReading> {
        let Ok(map) = self.readings.lock() else { return Vec::new() };
        let mut out: Vec<BatteryReading> = map.values().cloned().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn get(&self, id: &str) -> Option<BatteryReading> {
        self.readings.lock().ok()?.get(id).cloned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    Low(u8),
    Critical(u8),
    Charged,
}

#[derive(Debug, Default)]
pub struct DeviceWatch {
    low: bool,
    critical: bool,
    full: bool,
}

impl DeviceWatch {
    pub fn update(&mut self, pct: u8, charging: Option<bool>, threshold: u8) -> Option<Alert> {
        if charging == Some(true) || pct > threshold.saturating_add(REARM_MARGIN) {
            self.low = false;
            self.critical = false;
        }
        if charging == Some(true) {
            if pct >= 100 && !self.full {
                self.full = true;
                return Some(Alert::Charged);
            }
            return None;
        }
        if charging == Some(false) {
            self.full = false;
        }
        if pct <= CRITICAL_PCT && !self.critical {
            self.critical = true;
            self.low = true;
            return Some(Alert::Critical(pct));
        }
        if pct <= threshold && !self.low {
            self.low = true;
            return Some(Alert::Low(pct));
        }
        None
    }
}

#[derive(Debug, Default)]
pub struct BatteryWatch {
    devices: HashMap<String, DeviceWatch>,
}

impl BatteryWatch {
    pub fn check(&mut self, readings: &[(String, String, PowerState)], threshold: u8) -> Vec<(String, Alert)> {
        let mut out = Vec::new();
        for (id, name, p) in readings {
            let Some(pct) = p.battery_pct else { continue };
            if let Some(a) = self.devices.entry(id.clone()).or_default().update(pct, p.charging, threshold) {
                out.push((name.clone(), a));
            }
        }
        out
    }
}

/// `"Razer Basilisk V3 Pro"` → `"Basilisk V3 Pro"`.
pub fn short_name(name: &str) -> &str {
    name.strip_prefix("Razer ").unwrap_or(name)
}

/// Plain-language title and body for a battery notification.
pub fn words(name: &str, alert: Alert) -> (String, String) {
    let name = short_name(name);
    match alert {
        Alert::Low(p) => (format!("{name} battery is low"), format!("{p}% left.")),
        Alert::Critical(p) => (format!("{name} battery is very low"), format!("{p}% left. Charge it soon.")),
        Alert::Charged => (format!("{name} is charged"), "The battery is full.".into()),
    }
}

/// Read the battery of every connected device declaring `Feature::Power`.
pub fn fetch_readings(client: &DaemonClient) -> Vec<(String, String, PowerState)> {
    let Ok(devices) = client.call_blocking::<Vec<DeviceInfo>>(None, &Command::Devices) else {
        return Vec::new();
    };
    devices
        .into_iter()
        .filter(|d| d.features.contains(&Feature::Power))
        .filter_map(|d| {
            client.call_blocking::<PowerState>(Some(&d.id), &Command::PowerGet).ok().map(|p| (d.id, d.name, p))
        })
        .collect()
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(watch: &mut DeviceWatch, steps: &[(u8, Option<bool>)]) -> Vec<Option<Alert>> {
        steps.iter().map(|&(p, c)| watch.update(p, c, 20)).collect()
    }

    #[test]
    fn warns_once_per_threshold_per_discharge() {
        let mut w = DeviceWatch::default();
        let got = run(
            &mut w,
            &[(60, Some(false)), (20, Some(false)), (18, Some(false)), (10, Some(false)), (7, Some(false))],
        );
        assert_eq!(got, vec![None, Some(Alert::Low(20)), None, Some(Alert::Critical(10)), None]);
        let got = run(
            &mut w,
            &[(40, Some(true)), (100, Some(true)), (100, Some(true)), (99, Some(false)), (19, Some(false))],
        );
        assert_eq!(got, vec![None, Some(Alert::Charged), None, None, Some(Alert::Low(19))]);
    }

    #[test]
    fn first_reading_already_critical_gives_one_notification() {
        let mut w = DeviceWatch::default();
        assert_eq!(run(&mut w, &[(8, Some(false)), (8, Some(false))]), vec![Some(Alert::Critical(8)), None]);
    }

    #[test]
    fn unknown_charging_rearms_when_the_level_rises() {
        let mut w = DeviceWatch::default();
        let got = run(&mut w, &[(19, None), (22, None), (26, None), (20, None)]);
        assert_eq!(got, vec![Some(Alert::Low(19)), None, None, Some(Alert::Low(20))]);
        assert_eq!(w.update(100, None, 20), None, "no charged notice without knowing it charged");
    }

    #[test]
    fn devices_are_watched_separately_and_missing_levels_are_skipped() {
        let p = |pct: Option<u8>| PowerState { battery_pct: pct, charging: Some(false), ..PowerState::default() };
        let mut watch = BatteryWatch::default();
        let readings = vec![
            ("a".to_string(), "Razer Basilisk V3 Pro".to_string(), p(Some(15))),
            ("b".to_string(), "Razer DeathAdder V3 Pro".to_string(), p(None)),
        ];
        assert_eq!(watch.check(&readings, 20), vec![("Razer Basilisk V3 Pro".to_string(), Alert::Low(15))]);
        assert!(watch.check(&readings, 20).is_empty());
    }

    #[test]
    fn notification_words_are_plain() {
        assert_eq!(
            words("Razer Basilisk V3 Pro", Alert::Low(18)),
            ("Basilisk V3 Pro battery is low".into(), "18% left.".into())
        );
        assert_eq!(words("Razer Basilisk V3 Pro", Alert::Charged).0, "Basilisk V3 Pro is charged");
    }

    #[test]
    fn battery_cache_stores_sorts_updates_and_clears_readings() {
        let cache = BatteryCache::default();
        assert!(cache.list().is_empty());

        let first = vec![
            (
                "razer-deathadder-v3-pro".into(),
                "Razer DeathAdder V3 Pro".into(),
                PowerState { battery_pct: Some(64), charging: Some(true), ..PowerState::default() },
            ),
            (
                "razer-basilisk-v3-pro".into(),
                "Razer Basilisk V3 Pro".into(),
                PowerState { battery_pct: Some(78), charging: Some(false), ..PowerState::default() },
            ),
        ];
        cache.update(&first, 1_700_000_000);
        let list = cache.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "razer-basilisk-v3-pro");
        assert_eq!(list[0].battery_pct, Some(78));
        assert_eq!(list[1].id, "razer-deathadder-v3-pro");
        assert_eq!(list[1].charging, Some(true));

        let second = vec![(
            "razer-deathadder-v3-pro".into(),
            "Razer DeathAdder V3 Pro".into(),
            PowerState { battery_pct: Some(70), charging: Some(true), ..PowerState::default() },
        )];
        cache.update(&second, 1_700_000_600);
        assert_eq!(cache.list().len(), 1);

        cache.update(&[], 1_700_001_200);
        assert!(cache.list().is_empty());
    }
}
