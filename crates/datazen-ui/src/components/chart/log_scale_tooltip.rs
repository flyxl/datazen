
use rune::{col, text, El};

use super::chart_canvas::{ChartDataPoint, ChartValue};
use crate::ui::kit::kit;

pub const CONTENT_KEY: &str = "chart-log-scale-tooltip";
pub const ORIG_PREFIX: &str = "__orig__";
const BORDER_WIDTH: f32 = 1.0;
const ITEM_SEPARATOR: &str = " : ";

pub type PayloadView<'a> = &'a dyn Fn(&str) -> Option<f64>;

pub type FormatCompact<'a> = &'a dyn Fn(f64) -> String;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogScaleTooltipEntry {
    pub value: String,
    pub name: String,
}

pub fn chart_payload(point: &ChartDataPoint) -> impl Fn(&str) -> Option<f64> + '_ {
    move |key| match point.get(key) {
        Some(ChartValue::Number(n)) => Some(*n),
        _ => None,
    }
}

pub fn format_entry(
    value: &ChartValue,
    name: &ChartValue,
    payload: PayloadView<'_>,
    format_compact: FormatCompact<'_>,
) -> LogScaleTooltipEntry {
    let log_value = match value {
        ChartValue::Number(n) => *n,
        ChartValue::Null => 0.0,
        ChartValue::Text(s) => js_number(s),
    };
    let name_str = js_name_string(name);
    let value = match payload(&format!("{ORIG_PREFIX}{name_str}")) {
        Some(orig) if orig <= 0.0 => "0".to_string(),
        Some(orig) => format_compact(orig),
        None => format_compact(10.0_f64.powf(log_value)),
    };
    LogScaleTooltipEntry {
        value,
        name: name_str,
    }
}

pub struct LogScaleTooltip<'a> {
    entries: &'a [LogScaleTooltipEntry],
}

impl<'a> LogScaleTooltip<'a> {
    pub fn new(entries: &'a [LogScaleTooltipEntry]) -> Self {
        Self { entries }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let c = &k.c;
        col()
            .key(CONTENT_KEY)
            .fill(c.layer_01)
            .border(BORDER_WIDTH, c.border_base)
            .radius(k.radius.md)
            .children(self.entries.iter().enumerate().map(|(index, entry)| {
                text(item_text(entry))
                    .key(format!("{CONTENT_KEY}-item-{index}"))
                    .font(k.ty.text_xsmall)
                    .color(c.text_strong)
            }))
    }
}

fn item_text(entry: &LogScaleTooltipEntry) -> String {
    if entry.name.is_empty() {
        entry.value.clone()
    } else {
        format!("{}{ITEM_SEPARATOR}{}", entry.name, entry.value)
    }
}

fn js_number(s: &str) -> f64 {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

fn js_name_string(name: &ChartValue) -> String {
    match name {
        ChartValue::Null => String::new(),
        ChartValue::Text(s) => s.clone(),
        ChartValue::Number(n) => js_number_to_string(*n),
    }
}

fn js_number_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_string()
    } else if n.is_infinite() {
        if n < 0.0 {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        }
    } else if n == 0.0 {
        "0".to_string()
    } else {
        n.to_string()
    }
}
