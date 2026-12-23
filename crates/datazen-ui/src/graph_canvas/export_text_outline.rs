//! Generic path-only text for local vector/raster export. This deliberately
//! does not use Rune's private glyph atlas or its system-font fallback:
//! Parley (the existing Rune shaping engine) shapes; Skrifa emits outlines.
use std::{borrow::Cow, fmt::Write, sync::Arc};

use parley::{
    fontique::{Blob, Collection, CollectionOptions, SourceCache},
    FontContext, FontFamily, FontWeight, LayoutContext, PositionedLayoutItem, StyleProperty,
};
use skrifa::{
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{DrawSettings, OutlinePen},
    FontRef, GlyphId, MetadataProvider,
};

const MAX_INPUT: usize = 512;
const MAX_PATH: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutlineError {
    Invalid,
    MissingFont,
    MissingGlyph,
    TooLarge,
}

pub(crate) struct ExportOutliner {
    fonts: FontContext,
    layout: LayoutContext<()>,
}

#[derive(Debug)]
pub(crate) struct TextPaths {
    pub advance: f32,
    /// Commands and numbers only; never insert customer text in markup here.
    pub paths: Vec<String>,
}

impl ExportOutliner {
    pub(crate) fn from_bundled_fonts(fonts: &[&'static [u8]]) -> Result<Self, OutlineError> {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let mut registered = false;
        for data in fonts {
            let font = Blob::new(Arc::new(*data));
            registered |= !collection.register_fonts(font, None).is_empty();
        }
        if !registered {
            return Err(OutlineError::MissingFont);
        }
        Ok(Self {
            fonts: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            layout: LayoutContext::new(),
        })
    }

    /// Shape a single bounded line; path X is relative to the leading x=0
    /// edge, path Y to the line's baseline (positive points down in SVG).
    /// The supplied family list is product-owned, not a metadata identifier.
    pub(crate) fn shape(
        &mut self,
        text: &str,
        families: &str,
        size: f32,
        weight: f32,
    ) -> Result<TextPaths, OutlineError> {
        if text.len() > MAX_INPUT {
            return Err(OutlineError::TooLarge);
        }
        if !size.is_finite()
            || !weight.is_finite()
            || !(4.0..=96.0).contains(&size)
            || !(100.0..=900.0).contains(&weight)
            || families.is_empty()
            || families.len() > 128
            || text
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(OutlineError::Invalid);
        }
        if text.is_empty() {
            return Ok(TextPaths {
                advance: 0.0,
                paths: vec![],
            });
        }
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontSize(size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(
            Cow::Borrowed(families),
        )));
        let mut shaped = builder.build(text);
        shaped.break_all_lines(None);
        if shaped.len() != 1 {
            return Err(OutlineError::Invalid);
        }
        let advance = shaped.full_width();
        if !advance.is_finite() {
            return Err(OutlineError::Invalid);
        }
        let mut bytes = 0usize;
        let mut paths = Vec::new();
        for line in shaped.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                let data = run.font();
                let face = FontRef::from_index(data.data.as_ref(), data.index)
                    .map_err(|_| OutlineError::MissingFont)?;
                let coords = run
                    .normalized_coords()
                    .iter()
                    .map(|c| NormalizedCoord::from_bits(c.to_bits()))
                    .collect::<Vec<_>>();
                let location = LocationRef::new(&coords);
                let outlines = face.outline_glyphs();
                for glyph in glyph_run.positioned_glyphs() {
                    if glyph.id == 0 {
                        return Err(OutlineError::MissingGlyph);
                    }
                    let outline = outlines
                        .get(GlyphId::new(glyph.id))
                        .ok_or(OutlineError::MissingGlyph)?;
                    let mut pen = SvgPen {
                        x: glyph.x,
                        y: glyph.y - glyph_run.baseline(),
                        commands: String::new(),
                        valid: true,
                    };
                    outline
                        .draw(
                            DrawSettings::unhinted(Size::new(run.font_size()), location),
                            &mut pen,
                        )
                        .map_err(|_| OutlineError::MissingGlyph)?;
                    if !pen.valid {
                        return Err(OutlineError::Invalid);
                    }
                    if pen.commands.is_empty() {
                        continue;
                    }
                    bytes += pen.commands.len();
                    if bytes > MAX_PATH {
                        return Err(OutlineError::TooLarge);
                    }
                    paths.push(pen.commands);
                }
            }
        }
        if paths.is_empty() && !text.chars().all(char::is_whitespace) {
            return Err(OutlineError::MissingGlyph);
        }
        Ok(TextPaths { advance, paths })
    }
}

struct SvgPen {
    x: f32,
    y: f32,
    commands: String,
    valid: bool,
}
impl SvgPen {
    fn command(&mut self, marker: char, points: &[[f32; 2]]) {
        if self.commands.len() > MAX_PATH {
            self.valid = false;
            return;
        }
        self.commands.push(marker);
        for &[x, y] in points {
            let x = x + self.x;
            let y = self.y - y;
            if !x.is_finite() || !y.is_finite() || x.abs() > 131_072.0 || y.abs() > 131_072.0 {
                self.valid = false;
                return;
            }
            let _ = write!(self.commands, " {x:.3} {y:.3}");
        }
    }
}
impl OutlinePen for SvgPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.command('M', &[[x, y]]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.command('L', &[[x, y]]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.command('Q', &[[cx, cy], [x, y]]);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.command('C', &[[a, b], [c, d], [x, y]]);
    }
    fn close(&mut self) {
        self.command('Z', &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FAMILIES: &str = "Inter, Noto Sans SC";
    const FONTS: &[&[u8]] = &[
        include_bytes!("../../assets/Inter-Regular.ttf"),
        include_bytes!("../../assets/Inter-SemiBold.ttf"),
        include_bytes!("../../assets/NotoSansSC-Regular.ttf"),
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
}
