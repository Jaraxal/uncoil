//! Pure-Rust SVG path command parser (`M/L/H/V/C/Q/A/Z`, absolute & relative),
//! GPUI `PathBuilder` emission, and ray-casting point-in-polygon hit-testing.

use gpui::{Path, PathBuilder, Pixels, Point, point};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo { cx: f32, cy: f32, x: f32, y: f32 },
    CubicTo { c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32 },
    ArcTo { rx: f32, ry: f32, x_rot_deg: f32, large_arc: bool, sweep: bool, x: f32, y: f32 },
    Close,
}

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_ws_comma(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek_cmd(&mut self) -> Option<u8> {
        self.skip_ws_comma();
        let &b = self.bytes.get(self.pos)?;
        if b.is_ascii_alphabetic() { Some(b) } else { None }
    }

    fn read_cmd(&mut self) -> Option<u8> {
        let cmd = self.peek_cmd()?;
        self.pos += 1;
        Some(cmd)
    }

    fn has_number(&mut self) -> bool {
        self.skip_ws_comma();
        matches!(self.bytes.get(self.pos), Some(b'0'..=b'9' | b'-' | b'+' | b'.'))
    }

    fn read_flag(&mut self) -> Option<bool> {
        self.skip_ws_comma();
        let &b = self.bytes.get(self.pos)?;
        if b == b'0' {
            self.pos += 1;
            Some(false)
        } else if b == b'1' {
            self.pos += 1;
            Some(true)
        } else {
            None
        }
    }

    fn read_number(&mut self) -> Option<f32> {
        self.skip_ws_comma();
        let start = self.pos;
        if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        let mut has_digits = false;
        while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
            self.pos += 1;
            has_digits = true;
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
                has_digits = true;
            }
        }
        if !has_digits {
            self.pos = start;
            return None;
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            let exp_start = self.pos;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
                exp_digits = true;
            }
            if !exp_digits {
                self.pos = exp_start;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        s.parse::<f32>().ok().filter(|v| v.is_finite())
    }
}

/// Parse an SVG path `d` attribute into absolute [`PathCmd`] primitives.
pub fn parse_svg_path(d: &str) -> Vec<PathCmd> {
    let mut sc = Scanner::new(d);
    let mut cmds = Vec::new();
    let mut cur = (0.0f32, 0.0f32);
    let mut sub_start = (0.0f32, 0.0f32);
    let mut active_cmd = b'M';

    while {
        sc.skip_ws_comma();
        sc.pos < sc.bytes.len()
    } {
        if let Some(c) = sc.read_cmd() {
            active_cmd = c;
        } else if !sc.has_number() {
            break;
        }

        match active_cmd {
            b'M' | b'm' => {
                let rel = active_cmd == b'm';
                let (Some(x), Some(y)) = (sc.read_number(), sc.read_number()) else { break };
                let nx = if rel { cur.0 + x } else { x };
                let ny = if rel { cur.1 + y } else { y };
                cmds.push(PathCmd::MoveTo(nx, ny));
                cur = (nx, ny);
                sub_start = cur;
                active_cmd = if rel { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let rel = active_cmd == b'l';
                let (Some(x), Some(y)) = (sc.read_number(), sc.read_number()) else { break };
                let nx = if rel { cur.0 + x } else { x };
                let ny = if rel { cur.1 + y } else { y };
                cmds.push(PathCmd::LineTo(nx, ny));
                cur = (nx, ny);
            }
            b'H' | b'h' => {
                let rel = active_cmd == b'h';
                let Some(x) = sc.read_number() else { break };
                let nx = if rel { cur.0 + x } else { x };
                cmds.push(PathCmd::LineTo(nx, cur.1));
                cur.0 = nx;
            }
            b'V' | b'v' => {
                let rel = active_cmd == b'v';
                let Some(y) = sc.read_number() else { break };
                let ny = if rel { cur.1 + y } else { y };
                cmds.push(PathCmd::LineTo(cur.0, ny));
                cur.1 = ny;
            }
            b'C' | b'c' => {
                let rel = active_cmd == b'c';
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_number(),
                ) else {
                    break;
                };
                let (ox, oy) = if rel { cur } else { (0.0, 0.0) };
                let nx = ox + x;
                let ny = oy + y;
                cmds.push(PathCmd::CubicTo { c1x: ox + x1, c1y: oy + y1, c2x: ox + x2, c2y: oy + y2, x: nx, y: ny });
                cur = (nx, ny);
            }
            b'Q' | b'q' => {
                let rel = active_cmd == b'q';
                let (Some(cx), Some(cy), Some(x), Some(y)) =
                    (sc.read_number(), sc.read_number(), sc.read_number(), sc.read_number())
                else {
                    break;
                };
                let (ox, oy) = if rel { cur } else { (0.0, 0.0) };
                let nx = ox + x;
                let ny = oy + y;
                cmds.push(PathCmd::QuadTo { cx: ox + cx, cy: oy + cy, x: nx, y: ny });
                cur = (nx, ny);
            }
            b'A' | b'a' => {
                let rel = active_cmd == b'a';
                let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some(x), Some(y)) = (
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_number(),
                    sc.read_flag(),
                    sc.read_flag(),
                    sc.read_number(),
                    sc.read_number(),
                ) else {
                    break;
                };
                let (ox, oy) = if rel { cur } else { (0.0, 0.0) };
                let nx = ox + x;
                let ny = oy + y;
                cmds.push(PathCmd::ArcTo { rx, ry, x_rot_deg: rot, large_arc: large, sweep, x: nx, y: ny });
                cur = (nx, ny);
            }
            b'Z' | b'z' => {
                cmds.push(PathCmd::Close);
                cur = sub_start;
                if sc.peek_cmd().is_none() && !sc.has_number() {
                    break;
                }
            }
            _ => break,
        }
    }

    cmds
}

#[allow(clippy::too_many_arguments)]
fn emit_arc_as_lines(
    from: (f32, f32),
    rx_in: f32,
    ry_in: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
    to: (f32, f32),
    steps: usize,
    mut emit: impl FnMut(f32, f32),
) {
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-5 || ry < 1e-5 || (from.0 - to.0).hypot(from.1 - to.1) < 1e-5 {
        emit(to.0, to.1);
        return;
    }
    let phi = x_rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (from.0 - to.0) * 0.5;
    let dy2 = (from.1 - to.1) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-8);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p) / ry;
    let cyp = coef * -(ry * x1p) / rx;

    let cx = cos_p * cxp - sin_p * cyp + (from.0 + to.0) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (from.1 + to.1) * 0.5;

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = uy.atan2(ux);
    let mut dtheta = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let n = steps.max(4);
    for i in 1..=n {
        let ang = theta1 + dtheta * (i as f32 / n as f32);
        let (sa, ca) = ang.sin_cos();
        let ex = rx * ca;
        let ey = ry * sa;
        let px = cos_p * ex - sin_p * ey + cx;
        let py = sin_p * ex + cos_p * ey + cy;
        emit(px, py);
    }
}

fn push_into_builder(
    mut builder: PathBuilder,
    cmds: &[PathCmd],
    map: impl Fn(f32, f32) -> Point<Pixels>,
) -> Option<Path> {
    let mut cur = (0.0f32, 0.0f32);
    let mut sub_start = (0.0f32, 0.0f32);
    let mut any = false;
    for &cmd in cmds {
        match cmd {
            PathCmd::MoveTo(x, y) => {
                builder.move_to(map(x, y));
                cur = (x, y);
                sub_start = cur;
                any = true;
            }
            PathCmd::LineTo(x, y) => {
                builder.line_to(map(x, y));
                cur = (x, y);
                any = true;
            }
            PathCmd::QuadTo { cx, cy, x, y } => {
                builder.curve_to(map(x, y), map(cx, cy));
                cur = (x, y);
                any = true;
            }
            PathCmd::CubicTo { c1x, c1y, c2x, c2y, x, y } => {
                builder.cubic_bezier_to(map(x, y), map(c1x, c1y), map(c2x, c2y));
                cur = (x, y);
                any = true;
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, large_arc, sweep, x, y } => {
                emit_arc_as_lines(cur, rx, ry, x_rot_deg, large_arc, sweep, (x, y), 18, |px, py| {
                    builder.line_to(map(px, py));
                });
                cur = (x, y);
                any = true;
            }
            PathCmd::Close => {
                builder.close();
                cur = sub_start;
            }
        }
    }
    if !any {
        return None;
    }
    builder.build().ok()
}

pub fn build_fill_path(cmds: &[PathCmd], map: impl Fn(f32, f32) -> Point<Pixels>) -> Option<Path> {
    push_into_builder(PathBuilder::fill(), cmds, map)
}

pub fn build_stroke_path(cmds: &[PathCmd], width: Pixels, map: impl Fn(f32, f32) -> Point<Pixels>) -> Option<Path> {
    push_into_builder(PathBuilder::stroke(width), cmds, map)
}

pub fn build_polyline_stroke(
    pts: &[(f32, f32)],
    width: Pixels,
    map: impl Fn(f32, f32) -> Point<Pixels>,
) -> Option<Path> {
    if pts.len() < 2 {
        return None;
    }
    let mut b = PathBuilder::stroke(width);
    b.move_to(map(pts[0].0, pts[0].1));
    for &(x, y) in &pts[1..] {
        b.line_to(map(x, y));
    }
    b.build().ok()
}

pub fn map_point(x: f32, y: f32, ox: f32, oy: f32, scale: f32) -> Point<Pixels> {
    point(gpui::px(ox + x * scale), gpui::px(oy + y * scale))
}

/// Flatten commands into subpaths of `(x, y)` vertices for hit-testing.
pub fn flatten_subpaths(cmds: &[PathCmd], steps_per_curve: usize) -> Vec<Vec<(f32, f32)>> {
    let steps = steps_per_curve.max(2);
    let mut subpaths: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur_path: Vec<(f32, f32)> = Vec::new();
    let mut cur = (0.0f32, 0.0f32);
    for &cmd in cmds {
        match cmd {
            PathCmd::MoveTo(x, y) => {
                if cur_path.len() >= 2 {
                    subpaths.push(std::mem::take(&mut cur_path));
                } else {
                    cur_path.clear();
                }
                cur_path.push((x, y));
                cur = (x, y);
            }
            PathCmd::LineTo(x, y) => {
                cur_path.push((x, y));
                cur = (x, y);
            }
            PathCmd::QuadTo { cx, cy, x, y } => {
                for i in 1..=steps {
                    let t = i as f32 / steps as f32;
                    let mt = 1.0 - t;
                    let px = mt * mt * cur.0 + 2.0 * mt * t * cx + t * t * x;
                    let py = mt * mt * cur.1 + 2.0 * mt * t * cy + t * t * y;
                    cur_path.push((px, py));
                }
                cur = (x, y);
            }
            PathCmd::CubicTo { c1x, c1y, c2x, c2y, x, y } => {
                for i in 1..=steps {
                    let t = i as f32 / steps as f32;
                    let mt = 1.0 - t;
                    let px = mt * mt * mt * cur.0 + 3.0 * mt * mt * t * c1x + 3.0 * mt * t * t * c2x + t * t * t * x;
                    let py = mt * mt * mt * cur.1 + 3.0 * mt * mt * t * c1y + 3.0 * mt * t * t * c2y + t * t * t * y;
                    cur_path.push((px, py));
                }
                cur = (x, y);
            }
            PathCmd::ArcTo { rx, ry, x_rot_deg, large_arc, sweep, x, y } => {
                emit_arc_as_lines(cur, rx, ry, x_rot_deg, large_arc, sweep, (x, y), steps * 2, |px, py| {
                    cur_path.push((px, py));
                });
                cur = (x, y);
            }
            PathCmd::Close => {
                if let Some(&first) = cur_path.first() {
                    cur_path.push(first);
                }
                if cur_path.len() >= 3 {
                    subpaths.push(std::mem::take(&mut cur_path));
                } else {
                    cur_path.clear();
                }
            }
        }
    }
    if cur_path.len() >= 3 {
        subpaths.push(cur_path);
    }
    subpaths
}

pub fn flatten_polygon(cmds: &[PathCmd], steps_per_curve: usize) -> Vec<(f32, f32)> {
    flatten_subpaths(cmds, steps_per_curve).into_iter().next().unwrap_or_default()
}

/// Ray-casting point-in-polygon check (handles concave silhouettes and button regions).
pub fn point_in_polygon(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Extract numeric `(x, y)` pairs from a polyline string like `"M124.6 246.1 L124.2 249.0"`.
pub fn extract_points(d: &str) -> Vec<(f32, f32)> {
    let mut sc = Scanner::new(d);
    let mut pts = Vec::new();
    while sc.pos < sc.bytes.len() {
        sc.skip_ws_comma();
        if sc.peek_cmd().is_some() {
            let _ = sc.read_cmd();
            continue;
        }
        if let (Some(x), Some(y)) = (sc.read_number(), sc.read_number()) {
            pts.push((x, y));
        } else {
            break;
        }
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_svg_commands_and_hits_polygon() {
        let cmds = parse_svg_path("M0 0 H10 V10 L0 10 Z");
        assert_eq!(cmds.len(), 5);
        let poly = flatten_polygon(&cmds, 4);
        assert!(point_in_polygon(5.0, 5.0, &poly));
        assert!(!point_in_polygon(15.0, 5.0, &poly));

        let path = build_fill_path(&cmds, |x, y| point(gpui::px(x), gpui::px(y)));
        assert!(path.is_some());

        let spiral = parse_svg_path("M12 12a2 2 0 1 1 2-2 4 4 0 1 1-4-4 6 6 0 1 1-6 6 8 8 0 1 1 8 8");
        assert_eq!(spiral.len(), 5);
        assert!(build_stroke_path(&spiral, gpui::px(1.5), |x, y| point(gpui::px(x), gpui::px(y))).is_some());
    }

    #[test]
    fn parses_curves_and_relative_moves() {
        let cmds = parse_svg_path("M10 10 Q20 0 30 10 C40 20 50 20 60 10 m5 0 l10 5 h5 v-5 z");
        assert_eq!(cmds.len(), 8);
        assert_eq!(cmds[3], PathCmd::MoveTo(65.0, 10.0));
        assert_eq!(cmds[4], PathCmd::LineTo(75.0, 15.0));
        assert_eq!(cmds[5], PathCmd::LineTo(80.0, 15.0));
        assert_eq!(cmds[6], PathCmd::LineTo(80.0, 10.0));
    }
}
