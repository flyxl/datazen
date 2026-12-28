//! Passive literal marks in the mounted Native Query viewport. The search
//! cursor matches CM6's highlight rules for the supplied window; the window
//! comes from the measured rows of the Rune Kit field, including soft wraps.
use std::{collections::HashSet, ops::Range};

use rune::{memo, Color};

use super::{
    literal_cursor::{LiteralDocument, LiteralQuery},
    model::SqlEditor,
    plain_find::decode_input,
};

const DOCUMENT_LIMIT: usize = 128 * 1024;
const QUERY_LIMIT: usize = 1024;
const VISIBLE_MARK_LIMIT: usize = 8192;

struct Hit {
    range: Range<usize>,
    fill: Color,
}

pub(super) struct FindPaint(Vec<Hit>);

impl FindPaint {
    /// Project the mounted field's visible visual rows into UTF-8 offsets.
    /// Use the same shaping width and line height as the Rune input and gutter.
    pub(super) fn field_window(
        editor: &SqlEditor,
        style: rune::TextStyle,
        wrap: bool,
        wrapped: Option<&[super::compact_gutter::Line]>,
    ) -> Option<Range<usize>> {
        if !within_budget(editor) {
            return None;
        }
        let viewport = memo::window_layout_with("sql-editor-scroll", |r| (r[1], r[3]))?;
        let (origin, width) = memo::window_layout_with("code-pane/input", |r| (r[1], r[2]))?;
        let measured;
        let rows = if let Some(lines) = wrapped {
            lines
        } else {
            measured = rune::text::measure_lines(editor.doc(), style, wrap.then_some(width));
            &measured
        };
        let visible = visible_rows(viewport, origin, rows.len(), style.line_px())?;
        Some(rows.get(visible.start)?.0.start..rows.get(visible.end.checked_sub(1)?)?.0.end)
    }

    pub(super) fn spans(&self) -> impl Iterator<Item = rune::Span> + '_ {
        self.0
            .iter()
            .map(|hit| rune::Span::new(hit.range.start, hit.range.end).bg(hit.fill, 0.0))
    }

    pub(super) fn for_window(editor: &SqlEditor, window: Range<usize>, dark: bool) -> Option<Self> {
        if editor.find_regex || !can_paint(editor) {
            return None;
        }
        let raw = decode_input(&editor.find_input.text);
        let query = LiteralQuery::new(&raw, editor.find_match_case, editor.find_whole_word)?;
        // CM Text normalizes LF/CRLF. The Native row model does not support
        // standalone CR as a laid-out line break, so only project real CRLF.
        let doc = LiteralDocument::new(editor.doc(), true);
        let visible = query.visible_matches(&doc, window, VISIBLE_MARK_LIMIT)?;
        Self::from_ranges(editor, visible, dark)
    }
    pub(super) fn from_ranges(
        editor: &SqlEditor,
        visible: impl IntoIterator<Item = Range<usize>>,
        dark: bool,
    ) -> Option<Self> {
        let selected: HashSet<_> = editor
            .selection()
            .ranges()
            .iter()
            .map(|sel| sel.from()..sel.to())
            .collect();
        let (ordinary, current) = if dark {
            ("#00ffff8a", "#ff00ff8a")
        } else {
            ("#ffff0054", "#ff6a0054")
        };
        let ordinary = rune::color::hex(ordinary)?;
        let current = rune::color::hex(current)?;
        Some(Self(
            visible
                .into_iter()
                .map(|range| {
                    let fill = if selected.contains(&range) {
                        current
                    } else {
                        ordinary
                    };
                    Hit { range, fill }
                })
                .collect(),
        ))
    }
}

fn within_budget(editor: &SqlEditor) -> bool {
    // Go to Line has presentation priority over Find. Do not paint hidden
    // Find state during a transition between the two scoped panels.
    editor.find_open
        && editor.goto_lease.is_none()
        && !editor.find_input.text.is_empty()
        && editor.find_input.text.len() <= QUERY_LIMIT
        && editor.doc().len() <= DOCUMENT_LIMIT
}

fn can_paint(editor: &SqlEditor) -> bool {
    let bytes = editor.doc().as_bytes();
    within_budget(editor)
        && bytes
            .iter()
            .enumerate()
            .all(|(i, &b)| b != b'\r' || bytes.get(i + 1) == Some(&b'\n'))
}

/// The completion list overlays the field and does not affect row positions.
fn visible_rows(
    viewport: (f32, f32),
    anchor_y: f32,
    count: usize,
    row_height: f32,
) -> Option<Range<usize>> {
    let (top, height) = viewport;
    let (start, end) = (top - anchor_y, top + height - anchor_y);
    if row_height <= 0.0 || !start.is_finite() || !end.is_finite() || end <= start {
        return None;
    }
    let from = ((start / row_height).floor() as usize).min(count);
    let to = ((end / row_height).ceil() as usize).min(count);
    (from < to).then_some(from..to)
}

#[cfg(test)]
#[path = "find_paint_tests.rs"]
mod tests;
