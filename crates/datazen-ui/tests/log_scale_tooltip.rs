
use std::cell::RefCell;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::components::chart::chart_canvas::{ChartDataPoint, ChartValue};
use datazen_ui::components::chart::log_scale_tooltip::{
    chart_payload, format_entry, LogScaleTooltip, LogScaleTooltipEntry, CONTENT_KEY,
};
use datazen_ui::ui::kit::kit;


fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn recording_compact(seen: &RefCell<Vec<f64>>) -> impl Fn(f64) -> String + '_ {
    move |n: f64| {
        seen.borrow_mut().push(n);
        format!("<{n}>")
    }
}

fn asking_payload(
    asked: &RefCell<Vec<String>>,
    orig: Option<f64>,
) -> impl Fn(&str) -> Option<f64> + '_ {
    move |key: &str| {
        asked.borrow_mut().push(key.to_string());
        orig
    }
}

struct Probe {
    entries: Vec<LogScaleTooltipEntry>,
    dark: bool,
}

fn view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let tip = LogScaleTooltip::new(&s.entries).build(s.dark);
    col()
        .w_full()
        .h_full()
        .child(col().pin(Some(24.0), Some(24.0), None, None).child(tip))
}

fn chrome_runtime(
    entries: Vec<LogScaleTooltipEntry>,
    dark: bool,
    size: (f32, f32),
) -> Runtime<Probe> {
    let mut rt = Runtime::new(Probe { entries, dark }, view, size, env(dark));
    rt.frame(0.0);
    rt
}

fn entry(name: &str, value: &str) -> LogScaleTooltipEntry {
    LogScaleTooltipEntry {
        name: name.to_string(),
        value: value.to_string(),
    }
}


#[test]
fn a_positive_orig_shows_the_pretransform_number() {
    let seen = RefCell::new(Vec::new());
    let compact = recording_compact(&seen);
    let point = ChartDataPoint::new().with("__orig__count", ChartValue::Number(1234.0));
    let formatted = format_entry(
        &ChartValue::Number(3.09),
        &ChartValue::Text("count".into()),
        &chart_payload(&point),
        &compact,
    );
    assert_eq!(formatted.value, "<1234>");
    assert_eq!(formatted.name, "count");
    assert_eq!(seen.borrow().len(), 1, "one formatCompact call");
    assert!(
        (seen.borrow()[0] - 1234.0).abs() < 1e-9,
        "the seam received the orig itself, not 10^logValue"
    );
}

#[test]
fn nonpositive_origs_render_the_literal_zero() {
    for orig in [0.0, -0.0, -5.0] {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new().with("__orig__count", ChartValue::Number(orig));
        let formatted = format_entry(
            &ChartValue::Number(2.0),
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert_eq!(
            formatted.value, "0",
            "orig {orig}: React renders the literal '0'"
        );
        assert!(
            seen.borrow().is_empty(),
            "orig {orig}: the '0' arm skips formatCompact entirely"
        );
    }
}

#[test]
fn a_nan_orig_is_a_number_and_reaches_the_seam_as_nan() {
    let seen = RefCell::new(Vec::new());
    let compact = recording_compact(&seen);
    let point = ChartDataPoint::new().with("__orig__count", ChartValue::Number(f64::NAN));
    let formatted = format_entry(
        &ChartValue::Number(2.0),
        &ChartValue::Text("count".into()),
        &chart_payload(&point),
        &compact,
    );
    assert_eq!(formatted.value, "<NaN>");
    assert!(seen.borrow()[0].is_nan(), "the seam saw the NaN orig as-is");
}

#[test]
fn a_string_number_orig_is_not_a_number_and_falls_back() {
    let seen = RefCell::new(Vec::new());
    let compact = recording_compact(&seen);
    let point = ChartDataPoint::new().with("__orig__count", ChartValue::Text("12".into()));
    let formatted = format_entry(
        &ChartValue::Number(3.0),
        &ChartValue::Text("count".into()),
        &chart_payload(&point),
        &compact,
    );
    assert_eq!(formatted.value, "<1000>", "10^3, not the string '12'");
    assert!(
        (seen.borrow()[0] - 1000.0).abs() < 1e-9,
        "the fallback handed the seam 10^logValue"
    );
}

#[test]
fn positive_fractional_origs_cross_the_zero_boundary_to_the_seam() {
    for orig in [0.5, 0.001, 1e-9] {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new().with("__orig__count", ChartValue::Number(orig));
        let formatted = format_entry(
            &ChartValue::Number(2.0),
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert_eq!(
            formatted.value,
            format!("<{orig}>"),
            "orig {orig}: a positive fraction is the seam's, not the literal '0'"
        );
        assert!(
            (seen.borrow()[0] - orig).abs() < 1e-12,
            "orig {orig}: reached the seam unchanged"
        );
    }
}

#[test]
fn a_null_orig_slot_is_not_a_number_and_falls_back() {
    let seen = RefCell::new(Vec::new());
    let compact = recording_compact(&seen);
    let point = ChartDataPoint::new().with("__orig__count", ChartValue::Null);
    let formatted = format_entry(
        &ChartValue::Number(2.0),
        &ChartValue::Text("count".into()),
        &chart_payload(&point),
        &compact,
    );
    assert_eq!(
        formatted.value, "<100>",
        "typeof null !== 'number': 10^logValue, not a null-as-0 literal"
    );
    assert!(
        (seen.borrow()[0] - 100.0).abs() < 1e-9,
        "the fallback handed the seam 10^logValue"
    );
}


#[test]
fn the_fallback_arm_untransforms_the_log_value() {
    let cases = [
        (&ChartValue::Number(3.0), 1000.0),
        (&ChartValue::Text("2".into()), 100.0),
        (&ChartValue::Text(" 2 ".into()), 100.0),
        (&ChartValue::Null, 1.0),
    ];
    for (value, expected) in cases {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new().with("label", ChartValue::Text("a".into()));
        let formatted = format_entry(
            value,
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert_eq!(
            formatted.value,
            format!("<{expected}>"),
            "the seam's echo came back as the display value"
        );
        assert!(
            (seen.borrow()[0] - expected).abs() < 1e-9,
            "the seam received 10^logValue, not logValue"
        );
    }
}

#[test]
fn a_nonnumeric_value_is_nan_all_the_way_through() {
    for value in [
        &ChartValue::Text("12abc".into()),
        &ChartValue::Number(f64::NAN),
    ] {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new();
        let formatted = format_entry(
            value,
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert_eq!(formatted.value, "<NaN>");
        assert!(seen.borrow()[0].is_nan(), "10^NaN = NaN reached the seam");
    }
}

#[test]
fn fractional_and_negative_log_values_untransform_exactly() {
    let cases = [
        (&ChartValue::Number(0.5), 3.162_277_660_168_379_5),
        (&ChartValue::Text("0.5".into()), 3.162_277_660_168_379_5),
        (&ChartValue::Number(-2.0), 0.01),
        (&ChartValue::Number(-0.5), 0.316_227_766_016_837_94),
    ];
    for (value, expected) in cases {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new().with("label", ChartValue::Text("a".into()));
        let formatted = format_entry(
            value,
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert!(
            (seen.borrow()[0] - expected).abs() < 1e-9,
            "value {value:?}: the seam received 10^{expected}, untruncated and unabsed"
        );
        assert_eq!(
            formatted.value,
            format!("<{}>", seen.borrow()[0]),
            "the display is the seam's echo of the number it received"
        );
    }
}

#[test]
fn empty_and_all_space_string_values_coerce_to_zero() {
    for value in ["", "   ", "\t\n "] {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new();
        let formatted = format_entry(
            &ChartValue::Text(value.into()),
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        assert_eq!(
            formatted.value, "<1>",
            "value {value:?}: Number trims to '' and parses 0 → 10^0"
        );
        assert!(
            (seen.borrow()[0] - 1.0).abs() < 1e-9,
            "value {value:?}: the seam received 10^0, not 10^NaN"
        );
    }
}

#[test]
fn exponent_notation_strings_parse_the_way_number_does() {
    let cases = [
        ("1e2", 1e100),
        ("2e-1", 1.584_893_192_461_113_6),
    ];
    for (value, expected) in cases {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let point = ChartDataPoint::new();
        let formatted = format_entry(
            &ChartValue::Text(value.into()),
            &ChartValue::Text("count".into()),
            &chart_payload(&point),
            &compact,
        );
        let received = seen.borrow()[0];
        assert!(
            (received - expected).abs() <= expected.abs() * 1e-9,
            "value {value:?}: the seam received 10^Number({value:?})"
        );
        assert_eq!(
            formatted.value,
            format!("<{received}>"),
            "the display is the seam's echo of the number it received"
        );
    }
}


#[test]
fn name_string_semantics_follow_react() {
    let cases = [
        (&ChartValue::Null, ""),
        (&ChartValue::Text("sum".into()), "sum"),
        (&ChartValue::Number(42.0), "42"),
        (&ChartValue::Number(0.5), "0.5"),
        (&ChartValue::Number(-0.0), "0"),
        (&ChartValue::Number(f64::NAN), "NaN"),
        (&ChartValue::Number(f64::INFINITY), "Infinity"),
    ];
    for (name, name_str) in cases {
        let seen = RefCell::new(Vec::new());
        let compact = recording_compact(&seen);
        let asked = RefCell::new(Vec::new());
        let payload = asking_payload(&asked, None);
        let formatted = format_entry(&ChartValue::Number(2.0), name, &payload, &compact);
        assert_eq!(
            formatted.name, name_str,
            "String({name:?}) === {name_str:?}"
        );
        assert_eq!(
            *asked.borrow(),
            vec![format!("__orig__{name_str}")],
            "the payload view is asked for exactly __orig__ + the name string"
        );
    }
}


#[test]
fn the_content_box_paints_reacts_chrome_tokens_in_both_themes() {
    let entries = vec![entry("count", "1.2K"), entry("sum", "34")];
    let expected_lines = ["count : 1.2K", "sum : 34"];
    for dark in [true, false] {
        let rt = chrome_runtime(entries.clone(), dark, (960.0, 640.0));
        let k = kit(dark);
        let tip = element(&rt, CONTENT_KEY);
        assert_eq!(
            tip.fill, k.c.layer_01,
            "dark={dark}: surface-alt paints layer_01"
        );
        assert_eq!(
            tip.radius, k.radius.md,
            "dark={dark}: radius 6 is the md token"
        );
        assert!(
            (tip.radius - 6.0).abs() <= 0.5,
            "dark={dark}: the painted radius is React's 6"
        );
        for (index, expected) in expected_lines.iter().enumerate() {
            let line = element(&rt, &format!("{CONTENT_KEY}-item-{index}"));
            assert_eq!(
                line.text.as_deref(),
                Some(*expected),
                "dark={dark}: entry {index} renders name : value"
            );
            assert_eq!(
                line.text_color,
                Some(k.c.text_strong),
                "dark={dark}: var(--c-fg) is the strong foreground (the ChartView text-fg mapping)"
            );
            assert!(
                (line.rect[3] - k.ty.text_xsmall.line_height).abs() <= 0.5,
                "dark={dark}: the 12px face lays out the xsmall token's line: {:?}",
                line.rect
            );
            assert!(
                (line.rect[3] - 18.0).abs() <= 0.5,
                "dark={dark}: fontSize 12 rides an 18pt line: {:?}",
                line.rect
            );
            assert!(
                line.rect[3] < k.ty.text_small.line_height - 0.5,
                "dark={dark}: the line is the 12px档, not the 13px档"
            );
        }
        let first = element(&rt, &format!("{CONTENT_KEY}-item-0"));
        let second = element(&rt, &format!("{CONTENT_KEY}-item-1"));
        assert!(
            (first.rect[0] - tip.rect[0]).abs() <= 0.5 && (first.rect[1] - tip.rect[1]).abs() <= 0.5,
            "dark={dark}: no padding: the first line starts at the box's origin: tip {:?} line {:?}",
            tip.rect,
            first.rect
        );
        assert!(
            (second.rect[1] - (first.rect[1] + first.rect[3])).abs() <= 0.5,
            "dark={dark}: the entries stack in payload order: {:?} {:?}",
            first.rect,
            second.rect
        );
        assert!(
            (tip.rect[3] - 36.0).abs() <= 0.5,
            "dark={dark}: two 18pt lines = a 36pt box: {:?}",
            tip.rect
        );
        assert!(
            (tip.rect[2] - first.rect[2]).abs() <= 0.5,
            "dark={dark}: the box hugs its widest line: {:?} {:?}",
            tip.rect,
            first.rect
        );
    }
}

#[test]
fn a_nameless_entry_renders_the_value_alone() {
    let rt = chrome_runtime(vec![entry("", "999")], true, (480.0, 240.0));
    let line = element(&rt, &format!("{CONTENT_KEY}-item-0"));
    assert_eq!(line.text.as_deref(), Some("999"));
    let tip = element(&rt, CONTENT_KEY);
    assert!(
        (tip.rect[3] - 18.0).abs() <= 0.5,
        "one nameless 18pt line: {:?}",
        tip.rect
    );
}
