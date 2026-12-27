//! Real OS font-system regression test (`harness = false` so `MacPlatform::new` runs on the OS
//! main thread, as required by AppKit's `main_thread_marker()`).
//!
//! Guards against compiling `gpui_platform` without `font-kit`, which silently falls back to
//! `gpui::NoopTextSystem` and renders zero glyphs.

fn main() {
    let platform = gpui_platform::current_platform(true);
    let text_system = platform.text_system();

    let names = text_system.all_font_names();
    assert!(
        !names.is_empty(),
        "platform text_system().all_font_names() returned empty — ensure `font-kit` is enabled on `gpui_platform`"
    );

    let font_id = text_system
        .font_id(&gpui::font(".SystemUIFont"))
        .expect("expected .SystemUIFont to resolve via platform text system");
    let glyph = text_system.glyph_for_char(font_id, 'A').expect("expected .SystemUIFont to provide a glyph for 'A'");
    let bounds = text_system.typographic_bounds(font_id, glyph).expect("expected typographic bounds for glyph 'A'");
    assert!(
        bounds.size.width > 0.0 && bounds.size.height > 0.0,
        "expected non-zero glyph bounds for 'A', got {bounds:?}"
    );

    println!(
        "font_system: ok ({} font families, .SystemUIFont 'A' glyph {glyph:?} bounds {:?})",
        names.len(),
        bounds.size
    );
}
