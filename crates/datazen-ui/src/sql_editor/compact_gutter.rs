//! DataZen's compact SQL line-number gutter, composed around Rune's public CodeEditor.

use std::fmt::Write as _;
use std::ops::Range;

use rune::{col, el, text, Align, El, MotionIntent, Span, Spring, TextStyle};
use rune_kit::Kit;

const PAD_X: f32 = 7.0;
const PAD_Y: f32 = 8.0;

pub(super) struct GutterPlan {
    pub(super) width: f32,
    pub(super) field_rows: usize,
    text: String,
    active_num_range: Range<usize>,
    active_y: f32,
    active_h: f32,
    visual_rows: usize,
}

/// Measured once per view build, shared by the input, gutter and find overlay.
pub(super) type Line = (Range<usize>, f32);

impl GutterPlan {
    pub(super) fn render(self, style: TextStyle, min_rows: usize, k: &Kit) -> El {
        let rows = self.visual_rows.max(min_rows.max(1));
        let min_height = (rows as f32 * style.line_px() + 2.0 * PAD_Y).max(
            rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[3]).unwrap_or(0.0),
        );

        let mut numbers = text(self.text)
            .key("gutter-numbers")
            .font(style)
            .align(Align::End)
            .color(k.c.text_faint)
            .w_full()
            .unselectable();
        if self.active_num_range.start < self.active_num_range.end {
            numbers = numbers.spans(vec![Span::new(
                self.active_num_range.start,
                self.active_num_range.end,
            )
            .color(k.c.text_base)]);
        }

        let active_bg = k.c.hover.alpha(if k.dark {
            (k.c.hover.a * 1.1).clamp(0.05, 0.14)
        } else {
            (k.c.hover.a * 1.1).clamp(0.04, 0.10)
        });
        col()
            .key("gutter")
            .w(self.width)
            .min_w(self.width)
            .min_h(min_height)
            .py(PAD_Y)
            .px(PAD_X)
            .fill(k.c.layer_01)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
            .a11y_hidden()
            .child(
                el().key("gutter-active-line")
                    .pin(Some(0.0), Some(PAD_Y + self.active_y), Some(0.0), None)
                    .h(self.active_h)
                    .fill(active_bg)
                    .motion(Spring::NONE)
                    .motion_intent(MotionIntent::STEP),
            )
            .child(numbers)
    }

    pub(super) fn build(
        doc: &str,
        style: TextStyle,
        active_head: usize,
        wrapped: Option<&[Line]>,
    ) -> Self {
        let split = doc.get(..active_head).map_or(doc.len(), str::len);
        let active_line = newline_count(&doc[..split]);
        let line_count = active_line + newline_count(&doc[split..]) + 1;
        let field_rows = wrapped.map_or(line_count, |lines| lines.len().max(1));
        let line_px = style.line_px();
        let digits = digit_count(line_count);
        let width =
            (rune::text::measure(&"8".repeat(digits), &[], style, None).0 + 2.0 * PAD_X).ceil();
        let rows = wrapped.map(|lines| visual_rows_per_logical_line(doc, line_count, lines));

        let mut text = String::with_capacity(line_count * digits + field_rows);
        let mut active_num_range = 0..0;
        let mut active_y = 0.0;
        let mut active_h = line_px;
        let mut visual_rows = 0;
        for line in 0..line_count {
            let count = rows.as_ref().map_or(1, |value| value[line]);
            if line == active_line {
                active_y = visual_rows as f32 * line_px;
                active_h = count as f32 * line_px;
            }
            let start = text.len();
            let _ = write!(&mut text, "{}", line + 1);
            if line == active_line {
                active_num_range = start..text.len();
            }
            for _ in 1..count {
                text.push('\n');
            }
            if line + 1 < line_count {
                text.push('\n');
            }
            visual_rows += count;
        }

        Self {
            field_rows,
            width,
            text,
            active_num_range,
            active_y,
            active_h,
            visual_rows,
        }
    }
}

fn newline_count(doc: &str) -> usize {
    doc.bytes().filter(|byte| *byte == b'\n').count()
}

fn digit_count(value: usize) -> usize {
    if value < 10 {
        1
    } else {
        value.ilog10() as usize + 1
    }
}

fn visual_rows_per_logical_line(doc: &str, line_count: usize, lines: &[Line]) -> Vec<usize> {
    if doc.is_empty() {
        return vec![1];
    }

    let mut counts = vec![0; line_count];
    let bytes = doc.as_bytes();
    let mut cursor = 0;
    let mut logical = 0;
    for (range, _) in lines {
        let start = range.start.min(bytes.len());
        while cursor < start {
            if bytes[cursor] == b'\n' {
                logical += 1;
            }
            cursor += 1;
        }
        if let Some(count) = counts.get_mut(logical) {
            *count += 1;
        }
    }
    counts.iter_mut().for_each(|count| *count = (*count).max(1));
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_digit_sql_gutter_uses_compact_width() {
        let style = TextStyle::new(14.0, 400.0).lh(19.6);
        let plan = GutterPlan::build(
            "SELECT\n  id\nFROM customers",
            style,
            "SELECT\n".len(),
            None,
        );

        assert_eq!(plan.text, "1\n2\n3");
        assert!(plan.width < 28.0);
        assert_eq!(plan.active_y, style.line_px());
        assert_eq!(plan.active_h, style.line_px());
    }

    #[test]
    fn wrapped_gutter_adds_blank_rows_for_continuations() {
        let style = TextStyle::new(14.0, 400.0).lh(19.6);
        let doc = "SELECT alpha beta gamma delta epsilon zeta eta theta iota kappa\nFROM t";
        let width = rune::text::measure("FROM t", &[], style, None).0.ceil() + 1.0;
        let lines = rune::text::measure_lines(doc, style, Some(width));
        let plan = GutterPlan::build(doc, style, doc.len(), Some(&lines));

        assert!(plan.visual_rows > 2);
        assert!(plan.text.starts_with("1\n\n"));
        assert!(plan.text.ends_with("2"));
        assert_eq!(plan.field_rows, lines.len());
        assert_eq!(plan.visual_rows, lines.len());
        assert_eq!(&plan.text[plan.active_num_range], "2");
        assert_eq!(plan.active_h, style.line_px());
    }

    #[test]
    fn wrapped_final_line_and_empty_rows_keep_their_logical_numbers() {
        let style = TextStyle::new(14.0, 400.0).lh(19.6);
        let doc = "表\r\n\nSELECT a b c d e f g h";
        let lines = rune::text::measure_lines(doc, style, Some(44.0));
        let plan = GutterPlan::build(doc, style, doc.len(), Some(&lines));
        assert!(plan.text.starts_with("1\n2\n3\n"));
        assert_eq!(&plan.text[plan.active_num_range], "3");
        assert_eq!(plan.active_y, style.line_px() * 2.0);
        assert!(plan.active_h > style.line_px());
        let empty = GutterPlan::build("", style, 0, Some(&[]));
        assert_eq!((empty.field_rows, empty.visual_rows), (1, 1));
        assert_eq!(empty.text, "1");
    }
}
