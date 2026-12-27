//! Traced device geometry, SVG path parsing into GPUI `PathBuilder`, polygon hit-testing,
//! and UI catalogues ported from `apps/uncoil/src/lib/`.

pub mod catalog;
pub mod keyboards;
pub mod mice;
pub mod svg_path;

pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/art_assets.rs"));
}
