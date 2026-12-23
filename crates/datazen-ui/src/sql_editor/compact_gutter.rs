//! DataZen's compact SQL line-number gutter, composed around Rune's public CodeEditor.

use std::fmt::Write as _;
use std::ops::Range;

use rune::{col, el, text, Align, El, MotionIntent, Span, Spring, TextStyle};
use rune_kit::Kit;

const PAD_X: f32 = 7.0;
const PAD_Y: f32 = 8.0;

struct GutterPlan {
    width: f32,
    text: String,
    active_num_range: Range<usize>,
    active_y: f32,
    active_h: f32,
    visual_rows: usize,
}

pub(super) fn width(doc: &str, style: TextStyle) -> f32 {
    let line_count = logical_line_count(doc);
    let digits = digit_count(line_count);
    let probe = "8".repeat(digits);
    (rune::text::measure(&probe, &[], style, None).0 + 2.0 * PAD_X).ceil()
}

pub(super) fn build(
    doc: &str,
    active_head: usize,
    style: TextStyle,
    wrap: bool,
    min_rows: usize,
    k: &Kit,
) -> El {
    let wrap_width = wrap
        .then(|| rune::memo::window_layout_with("code-pane/input", |rect| rect[2]))
        .flatten()
        .filter(|value| value.is_finite() && *value > 0.0);
    let active_line = doc
        .get(..active_head.min(doc.len()))
        .unwrap_or(doc)
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count();
    let plan = GutterPlan::build(doc, style, active_line, wrap_width);
    let rows = plan.visual_rows.max(min_rows.max(1));
    let min_height = (rows as f32 * style.line_px() + 2.0 * PAD_Y)
        .max(rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[3]).unwrap_or(0.0));

    let mut numbers = text(plan.text.clone())
        .key("gutter-numbers")
        .font(style)
        .align(Align::End)
        .color(k.c.text_faint)
        .w_full()
        .unselectable();
    if plan.active_num_range.start < plan.active_num_range.end {
        numbers = numbers.spans(vec![Span::new(
            plan.active_num_range.start,
            plan.active_num_range.end,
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
        .w(plan.width)
        .min_w(plan.width)
        .min_h(min_height)
        .py(PAD_Y)
        .px(PAD_X)
        .fill(k.c.layer_01)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
        .a11y_hidden()
        .child(
            el().key("gutter-active-line")
                .pin(Some(0.0), Some(PAD_Y + plan.active_y), Some(0.0), None)
                .h(plan.active_h)
                .fill(active_bg)
                .motion(Spring::NONE)
                .motion_intent(MotionIntent::STEP),
        )
        .child(numbers)
}

impl GutterPlan {
    fn build(doc: &str, style: TextStyle, active_line: usize, wrap_width: Option<f32>) -> Self {
        let line_count = logical_line_count(doc);
        let active_line = active_line.min(line_count - 1);
        let line_px = style.line_px();
        let digits = digit_count(line_count);
        let width =
            (rune::text::measure(&"8".repeat(digits), &[], style, None).0 + 2.0 * PAD_X).ceil();
        let rows =
            wrap_width.map(|value| visual_rows_per_logical_line(doc, line_count, style, value));

        let mut text = String::with_capacity(doc.len() / 4 + line_count * 2);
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
            width,
            text,
            active_num_range,
            active_y,
            active_h,
            visual_rows,
        }
    }
}

fn logical_line_count(doc: &str) -> usize {
    doc.bytes().filter(|byte| *byte == b'\n').count() + 1
}

fn digit_count(value: usize) -> usize {
    if value < 10 {
        1
    } else {
        value.ilog10() as usize + 1
    }
}

fn visual_rows_per_logical_line(
    doc: &str,
    line_count: usize,
    style: TextStyle,
    wrap_width: f32,
) -> Vec<usize> {
    if doc.is_empty() {
        return vec![1];
    }

    let mut counts = vec![0; line_count];
    let bytes = doc.as_bytes();
    let mut cursor = 0;
    let mut logical = 0;
    for (range, _) in rune::text::measure_lines(doc, style, Some(wrap_width)) {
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
        let plan = GutterPlan::build("SELECT\n  id\nFROM customers", style, 1, None);

        assert_eq!(plan.text, "1\n2\n3");
        assert!(plan.width < 28.0);
        assert_eq!(plan.active_y, style.line_px());
        assert_eq!(plan.active_h, style.line_px());
    }

    #[test]
    fn wrapped_gutter_adds_blank_rows_for_continuations() {
        let style = TextStyle::new(14.0, 400.0).lh(19.6);
        let doc = "SELECT alpha beta gamma delta epsilon zeta eta theta iota kappa\nFROM t";
        let plan = GutterPlan::build(doc, style, 1, Some(48.0));

        assert!(plan.visual_rows > 2);
        assert!(plan.text.starts_with("1\n\n"));
        assert!(plan.text.ends_with("2"));
    }
}
