//! Keyboard case art and key frame grouping, loaded from `apps/uncoil/src/lib/art/keyboards/*.json`
//! plus the hand-measured BlackWidow V4 Pro 75% (screen and side dial).

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use uncoil_core::layout::{PlacedDevice, Shape};

use super::generated::KEYBOARD_ART_FILES;

#[derive(Debug, Clone, Deserialize)]
pub struct KeyboardArt {
    pub case: [f32; 4],
    #[serde(default)]
    pub lip: Option<f32>,
    #[serde(default)]
    pub oled: Option<[f32; 4]>,
    #[serde(default)]
    pub side_dial: Option<[f32; 2]>,
    #[serde(default)]
    pub side_buttons: Vec<[f32; 2]>,
    #[serde(default)]
    pub frames: Vec<Vec<String>>,
    #[serde(default)]
    pub rest: Option<[f32; 4]>,
}

pub fn is_strip_led(name: &str) -> bool {
    name.strip_prefix("WR").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn registry() -> &'static HashMap<String, KeyboardArt> {
    static MAP: OnceLock<HashMap<String, KeyboardArt>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::new();
        for &(id, json) in KEYBOARD_ART_FILES {
            if let Ok(art) = serde_json::from_str::<KeyboardArt>(json) {
                map.insert(id.to_string(), art);
            }
        }
        // BlackWidow V4 Pro 75% measured geometry matching apps/uncoil/src/lib/art/keyboards.ts
        map.insert(
            "razer-blackwidow-v4-pro-75".to_string(),
            KeyboardArt {
                case: [-0.42, -0.75, 16.77, 7.81],
                lip: Some(6.78),
                oled: Some([13.3, -0.07, 3.0, 1.02]),
                side_dial: Some([-0.07, 0.95]),
                side_buttons: vec![[1.4, 2.0]],
                frames: vec![vec!["Delete".into(), "Page Up".into(), "Page Down".into(), "Insert".into()]],
                rest: None,
            },
        );
        map
    })
}

pub fn keyboard_art(id: &str) -> Option<&'static KeyboardArt> {
    registry().get(id)
}

pub fn all_keyboard_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = registry().keys().map(String::as_str).collect();
    ids.sort_unstable();
    ids
}

/// Union-find key grouping into recessed frames matching `Keyboard.svelte` / `keyboards.ts`.
pub fn key_frames(keys: &[&Shape], own: &[Vec<String>], pad: f32, gap: f32) -> Vec<Vec<[f32; 4]>> {
    if keys.is_empty() {
        return Vec::new();
    }
    let set_of = |s: &Shape| -> Option<usize> { own.iter().position(|g| g.iter().any(|n| n == &s.name)) };
    let rect = |s: &Shape| [s.x - s.w / 2.0, s.y - s.h / 2.0, s.x + s.w / 2.0, s.y + s.h / 2.0];
    let near = |a: &Shape, b: &Shape| {
        let [ax0, ay0, ax1, ay1] = rect(a);
        let [bx0, by0, bx1, by1] = rect(b);
        let dx = (bx0 - ax1).max(ax0 - bx1).max(0.0);
        let dy = (by0 - ay1).max(ay0 - by1).max(0.0);
        dx < gap && dy < gap && set_of(a) == set_of(b)
    };
    let mut parent: Vec<usize> = (0..keys.len()).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for i in 0..keys.len() {
        for j in (i + 1)..keys.len() {
            if near(keys[i], keys[j]) {
                let ri = find(&mut parent, i);
                let rj = find(&mut parent, j);
                if ri != rj {
                    parent[ri] = rj;
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<[f32; 4]>> = HashMap::new();
    for (i, s) in keys.iter().enumerate() {
        let g = find(&mut parent, i);
        let [x0, y0, x1, y1] = rect(s);
        groups.entry(g).or_default().push([x0 - pad, y0 - pad, x1 - x0 + pad * 2.0, y1 - y0 + pad * 2.0]);
    }
    let mut out: Vec<Vec<[f32; 4]>> = groups.into_values().collect();
    out.sort_by(|a, b| a[0][1].total_cmp(&b[0][1]).then_with(|| a[0][0].total_cmp(&b[0][0])));
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoardExtent {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub ox: f32,
    pub oy: f32,
}

impl BoardExtent {
    pub fn width(self) -> f32 {
        (self.x1 - self.x0).max(0.01)
    }

    pub fn height(self) -> f32 {
        (self.y1 - self.y0).max(0.01)
    }
}

pub fn board_extent(device: &PlacedDevice, pad: f32) -> BoardExtent {
    let keys: Vec<&Shape> = device.shapes.iter().filter(|s| s.is_key && !is_strip_led(&s.name)).collect();
    let ox = keys.iter().map(|s| s.x - s.w / 2.0).reduce(f32::min).unwrap_or(device.x);
    let oy = keys.iter().map(|s| s.y - s.h / 2.0).reduce(f32::min).unwrap_or(device.y);
    let mut x0 = device.x - pad;
    let mut y0 = device.y - pad;
    let mut x1 = device.x + device.w + pad;
    let mut y1 = device.y + device.h + pad;
    if let Some(art) = keyboard_art(&device.id) {
        let [l, t, r, b] = art.case;
        x0 = x0.min(ox + l - 0.05);
        y0 = y0.min(oy + t - 0.05);
        x1 = x1.max(ox + r + if art.side_dial.is_some() { 0.22 } else { 0.05 });
        y1 = y1.max(oy + b + 0.05);
        if let Some(rest) = art.rest {
            y1 = y1.max(oy + rest[3] + 0.4);
        }
    }
    BoardExtent { x0, y0, x1, y1, ox, oy }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_all_keyboard_art_json_and_blackwidow_v4_pro_75() {
        assert!(keyboard_art("razer-blackwidow-v4-pro-75").is_some());
        assert!(keyboard_art("razer-blackwidow-v4-75").is_some());
        assert!(keyboard_art("razer-blackwidow-v4-pro").unwrap().rest.is_some());
        assert_eq!(all_keyboard_ids().len(), KEYBOARD_ART_FILES.len() + 1);
        assert!(is_strip_led("WR1"));
        assert!(is_strip_led("WR12"));
        assert!(!is_strip_led("W"));
    }
}
