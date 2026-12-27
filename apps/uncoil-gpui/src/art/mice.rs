//! Traced mouse silhouettes, panel seams, button regions, and underglow strip geometry,
//! loaded from `apps/uncoil/src/lib/art/mice/*.json` and `apps/uncoil/src/lib/art/basilisk.ts`.

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::generated::{BASILISK_TS, MOUSE_ART_FILES};
use super::svg_path::{PathCmd, extract_points, flatten_polygon, parse_svg_path, point_in_polygon};

/// Uncoil's spiral brand mark in a 24×24 viewBox.
pub const SPIRAL_SVG: &str = "M12 12a2 2 0 1 1 2-2 4 4 0 1 1-4-4 6 6 0 1 1-6 6 8 8 0 1 1 8 8";

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct BoxRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MouseArtJson {
    pub view: BoxRect,
    pub body_box: BoxRect,
    pub body: String,
    #[serde(default)]
    pub seams: Vec<String>,
    #[serde(default)]
    pub region: HashMap<String, String>,
    pub well: String,
    pub tread: String,
    pub logo: [f32; 2],
    #[serde(default)]
    pub strip: Vec<[f32; 2]>,
    #[serde(default)]
    pub callouts: HashMap<String, [f32; 2]>,
    #[serde(default)]
    pub grips: Vec<String>,
}

/// Pre-parsed mouse art ready for zero-allocation 60 fps canvas rendering and button hit-testing.
pub struct MouseArt {
    pub view: BoxRect,
    pub body_box: BoxRect,
    pub body_cmds: Vec<PathCmd>,
    pub body_poly: Vec<(f32, f32)>,
    pub seam_cmds: Vec<Vec<PathCmd>>,
    pub region_cmds: HashMap<String, Vec<PathCmd>>,
    pub region_polys: HashMap<String, Vec<(f32, f32)>>,
    pub well_cmds: Vec<PathCmd>,
    pub tread_cmds: Vec<PathCmd>,
    pub logo: [f32; 2],
    pub strip: Vec<(f32, f32)>,
    pub callouts: HashMap<String, [f32; 2]>,
    pub grip_cmds: Vec<Vec<PathCmd>>,
    pub drawn: bool,
}

impl MouseArt {
    fn from_json(j: MouseArtJson, drawn: bool) -> Self {
        let body_cmds = parse_svg_path(&j.body);
        let body_poly = flatten_polygon(&body_cmds, 4);
        let seam_cmds = j.seams.iter().map(|s| parse_svg_path(s)).collect();
        let mut region_cmds = HashMap::new();
        let mut region_polys = HashMap::new();
        for (name, d) in j.region {
            let cmds = parse_svg_path(&d);
            let poly = flatten_polygon(&cmds, 4);
            region_cmds.insert(name.clone(), cmds);
            region_polys.insert(name, poly);
        }
        let well_cmds = parse_svg_path(&j.well);
        let tread_cmds = parse_svg_path(&j.tread);
        let grip_cmds = j.grips.iter().map(|s| parse_svg_path(s)).collect();
        let strip = j.strip.into_iter().map(|[x, y]| (x, y)).collect();
        Self {
            view: j.view,
            body_box: j.body_box,
            body_cmds,
            body_poly,
            seam_cmds,
            region_cmds,
            region_polys,
            well_cmds,
            tread_cmds,
            logo: j.logo,
            strip,
            callouts: j.callouts,
            grip_cmds,
            drawn,
        }
    }

    /// Hit-test a point in mouse-art coordinates, preferring small buttons over main clicks
    /// and clipping `LEFT_CLICK` / `RIGHT_CLICK` against `body_poly` like SVG `clip-path`.
    pub fn hit_test(&self, px: f32, py: f32, available: impl Fn(&str) -> bool) -> Option<&'static str> {
        const ORDER: &[&str] = &[
            "WHEEL_UP",
            "WHEEL_DOWN",
            "WHEEL_LEFT",
            "WHEEL_RIGHT",
            "WHEEL_CLICK",
            "SCROLL_MODE",
            "DPI_BUTTON",
            "FORWARD",
            "BACK",
            "CLUTCH",
            "LEFT_CLICK",
            "RIGHT_CLICK",
        ];
        let in_body = point_in_polygon(px, py, &self.body_poly);
        for &name in ORDER {
            if !available(name) {
                continue;
            }
            if (name == "LEFT_CLICK" || name == "RIGHT_CLICK") && !in_body {
                continue;
            }
            if let Some(poly) = self.region_polys.get(name)
                && point_in_polygon(px, py, poly)
            {
                return Some(name);
            }
        }
        None
    }
}

fn parse_ts_const_str(src: &str, name: &str) -> Option<String> {
    let needle = format!("export const {name} = '");
    let after = src.split_once(&needle)?.1;
    let value = after.split_once("';")?.0;
    Some(value.to_string())
}

fn parse_ts_const_json<T: for<'de> Deserialize<'de>>(src: &str, name: &str) -> Option<T> {
    let marker = format!("export const {name}");
    let after = src.split_once(&marker)?.1;
    let eq = after.split_once('=')?.1.trim_start();
    let json_slice = if let Some(stripped) = eq.strip_prefix('{') {
        let end = find_matching(stripped, '{', '}')?;
        format!("{{{}}}", &stripped[..end])
    } else {
        let stripped = eq.strip_prefix('[')?;
        let end = find_matching(stripped, '[', ']')?;
        format!("[{}]", &stripped[..end])
    };
    serde_json::from_str(&json_slice).ok()
}

fn find_matching(s: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 1usize;
    let mut in_str = false;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn parse_ts_box(src: &str, name: &str) -> Option<BoxRect> {
    let marker = format!("export const {name} = {{");
    let after = src.split_once(&marker)?.1;
    let inner = after.split_once("};")?.0;
    let read = |key: &str| -> Option<f32> {
        let pat = format!("{key}:");
        let rest = inner.split_once(&pat)?.1.trim_start();
        let num_end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
        rest[..num_end].parse().ok()
    };
    Some(BoxRect { x: read("x")?, y: read("y")?, w: read("w")?, h: read("h")? })
}

fn parse_basilisk() -> MouseArt {
    #[derive(Deserialize)]
    struct StripSeg {
        d: String,
    }
    let view = parse_ts_box(BASILISK_TS, "VIEW").expect("basilisk VIEW");
    let body_box = parse_ts_box(BASILISK_TS, "BODY_BOX").expect("basilisk BODY_BOX");
    let body = parse_ts_const_str(BASILISK_TS, "BODY").expect("basilisk BODY");
    let seams: Vec<String> = parse_ts_const_json(BASILISK_TS, "SEAMS").expect("basilisk SEAMS");
    let region: HashMap<String, String> = parse_ts_const_json(BASILISK_TS, "REGION").expect("basilisk REGION");
    let grips: Vec<String> = parse_ts_const_json(BASILISK_TS, "GRIPS").expect("basilisk GRIPS");
    let well = parse_ts_const_str(BASILISK_TS, "WELL").expect("basilisk WELL");
    let tread = parse_ts_const_str(BASILISK_TS, "TREAD").expect("basilisk TREAD");
    let logo: [f32; 2] = parse_ts_const_json(BASILISK_TS, "LOGO").expect("basilisk LOGO");
    let strip_segs: Vec<StripSeg> =
        parse_ts_const_json(BASILISK_TS, "STRIP_SEGMENTS").expect("basilisk STRIP_SEGMENTS");
    let strip: Vec<[f32; 2]> =
        strip_segs.into_iter().flat_map(|seg| extract_points(&seg.d)).map(|(x, y)| [x, y]).collect();
    let callouts = HashMap::from([
        ("WHEEL_CLICK".into(), [262.0, 238.0]),
        ("SCROLL_MODE".into(), [255.0, 330.0]),
        ("DPI_BUTTON".into(), [255.0, 362.0]),
        ("FORWARD".into(), [108.0, 242.0]),
        ("BACK".into(), [106.0, 284.0]),
        ("CLUTCH".into(), [84.0, 342.0]),
    ]);
    MouseArt::from_json(
        MouseArtJson { view, body_box, body, seams, region, well, tread, logo, strip, callouts, grips },
        true,
    )
}

fn registry() -> &'static HashMap<String, MouseArt> {
    static MAP: OnceLock<HashMap<String, MouseArt>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::new();
        map.insert("razer-basilisk-v3-pro".to_string(), parse_basilisk());
        for &(id, json) in MOUSE_ART_FILES {
            if let Ok(parsed) = serde_json::from_str::<MouseArtJson>(json) {
                map.insert(id.to_string(), MouseArt::from_json(parsed, false));
            }
        }
        map
    })
}

pub fn mouse_art(id: &str) -> Option<&'static MouseArt> {
    registry().get(id)
}

pub fn all_mouse_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = registry().keys().map(String::as_str).collect();
    ids.sort_unstable();
    ids
}

/// Subdivide the mouse underglow outline into `count` contiguous polylines by arc length.
pub fn strip_parts(art: &MouseArt, count: usize) -> Vec<Vec<(f32, f32)>> {
    let s = &art.strip;
    if count == 0 || s.len() < 2 {
        return Vec::new();
    }
    let mut d = Vec::with_capacity(s.len());
    d.push(0.0f32);
    for i in 1..s.len() {
        let seg = (s[i].0 - s[i - 1].0).hypot(s[i].1 - s[i - 1].1);
        d.push(d[i - 1] + seg);
    }
    let total = *d.last().unwrap_or(&0.0);
    if total <= 0.0 {
        return Vec::new();
    }
    let at = |len: f32| -> (f32, f32) {
        let mut i = 1;
        while i < s.len() - 1 && d[i] < len {
            i += 1;
        }
        let span = d[i] - d[i - 1];
        let u = if span > 0.0 { ((len - d[i - 1]) / span).clamp(0.0, 1.0) } else { 0.0 };
        (s[i - 1].0 + (s[i].0 - s[i - 1].0) * u, s[i - 1].1 + (s[i].1 - s[i - 1].1) * u)
    };
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        let a = total * k as f32 / count as f32;
        let b = total * (k + 1) as f32 / count as f32;
        let mut part = vec![at(a)];
        for (i, &pt) in s.iter().enumerate() {
            if d[i] > a && d[i] < b {
                part.push(pt);
            }
        }
        part.push(at(b));
        out.push(part);
    }
    out
}

pub struct MouseLedRoles<'a> {
    pub wheel: Option<&'a str>,
    pub logo: Option<&'a str>,
    pub strip: Vec<&'a str>,
}

pub fn led_roles(shapes: &[String]) -> MouseLedRoles<'_> {
    let wheel = shapes.iter().find(|s| s.to_ascii_lowercase().contains("wheel")).map(String::as_str);
    let logo = shapes.iter().find(|s| s.to_ascii_lowercase().contains("logo")).map(String::as_str);
    let strip = shapes.iter().map(String::as_str).filter(|&s| Some(s) != wheel && Some(s) != logo).collect();
    MouseLedRoles { wheel, logo, strip }
}

pub fn spiral_cmds() -> &'static [PathCmd] {
    static CMDS: OnceLock<Vec<PathCmd>> = OnceLock::new();
    CMDS.get_or_init(|| parse_svg_path(SPIRAL_SVG))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::svg_path::build_fill_path;
    use gpui::{point, px};

    #[test]
    fn parses_all_11_traced_mice_and_builds_paths() {
        let ids = all_mouse_ids();
        assert_eq!(ids.len(), MOUSE_ART_FILES.len() + 1);
        for id in ids {
            let art = mouse_art(id).expect("mouse art present");
            assert!(art.body_poly.len() >= 10, "{id} body poly too short");
            let built = build_fill_path(&art.body_cmds, |x, y| point(px(x), px(y)));
            assert!(built.is_some(), "{id} failed to build GPUI path");
        }
    }

    #[test]
    fn basilisk_hit_testing_clips_main_buttons_to_body() {
        let art = mouse_art("razer-basilisk-v3-pro").unwrap();
        let all = |_: &str| true;
        // Inside body, left button area
        assert_eq!(art.hit_test(165.0, 260.0, all), Some("LEFT_CLICK"));
        // Outside body (upper-left empty corner where raw LEFT_CLICK path extends)
        assert_eq!(art.hit_test(10.0, 10.0, all), None);
        // Wheel click inside well
        assert_eq!(art.hit_test(240.0, 255.0, all), Some("WHEEL_CLICK"));
        // Clutch on left thumb rest
        assert_eq!(art.hit_test(96.0, 336.0, all), Some("CLUTCH"));
        assert!(!strip_parts(art, 11).is_empty());
    }
}
