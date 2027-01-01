use super::*;
const FAMILIES: &str = "Inter, Noto Sans SC";
const FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/Inter-Regular.ttf"),
    include_bytes!("../../../assets/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/NotoSansSC-Regular.ttf"),
];
#[test]
fn real_latin_combining_cjk_and_markup_shape_into_local_paths() {
    let mut s = ExportOutliner::from_bundled_fonts(FONTS).unwrap();
    for input in [
        "region, code",
        "inventory",
        "A<&\":e\u{301}",
        "仓库_编号",
        "A 中 B",
    ] {
        let out = s.shape(input, FAMILIES, 12.0, 400.0).unwrap();
        assert!(out.advance > 0.0 && !out.paths.is_empty(), "{input}");
        assert!(out
            .paths
            .iter()
            .all(|p| p.starts_with('M') && !p.contains('<') && !p.contains('&')));
    }
    let a = s.shape("A V", FAMILIES, 12.0, 400.0).unwrap();
    let b = s.shape("AV", FAMILIES, 12.0, 400.0).unwrap();
    assert!(a.advance > b.advance);
}
#[test]
fn rejects_bounded_input_or_missing_local_glyph_without_quietly_dropping_text() {
    let mut s = ExportOutliner::from_bundled_fonts(FONTS).unwrap();
    assert!(matches!(
        s.shape(&"A".repeat(513), FAMILIES, 12.0, 400.0),
        Err(OutlineError::TooLarge)
    ));
    assert!(matches!(
        s.shape("A\nB", FAMILIES, 12.0, 400.0),
        Err(OutlineError::Invalid)
    ));
    assert!(matches!(
        s.shape("X\u{10fffd}", FAMILIES, 12.0, 400.0),
        Err(OutlineError::MissingGlyph)
    ));
}
