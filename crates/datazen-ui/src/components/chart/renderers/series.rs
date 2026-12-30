//! Shared values, scale selection, axes and stroke geometry. Renderers
//! consume this data without depending on one another.
use super::super::chart_canvas::{ChartConfig, ChartDataPoint, ChartValue};
use super::super::log_scale_tooltip::ORIG_PREFIX;
use crate::support::chart_series_overlap::dash_map;
use rune_kit::Kit;
use std::{collections::BTreeMap, rc::Rc};

/// JS `Number(str)`: trimmed, `''` is 0, decimal grammar, else NaN (the
/// JS-only hex/inf spellings deviate — T136's docs spell out the same caveat).
fn js_number(s: &str) -> f64 {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// JS `String(n)` for the representable forms. Shared with the bar engine
/// (T192) — the plain-tooltip and `LabelList` value displays read the same
/// coercion, so the slice is `pub` and both engines import it.
pub fn js_string(n: f64) -> String {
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

/// `transform.ts`'s `toNumber`: numbers pass (NaN included — JS
/// `typeof NaN === 'number'`), strings parse (a finite parse is the number,
/// a NaN parse is null), null → null. Shared with the bar engine (T192):
/// `computeLogScaleHint`/`mapToLogScale` are one seam family, so the bar
/// engine reads series slots through the same coercion rather than forking it.
pub fn to_number(v: &ChartValue) -> Option<f64> {
    match v {
        ChartValue::Number(n) => Some(*n),
        ChartValue::Text(s) => {
            let n = js_number(s);
            (!n.is_nan()).then_some(n)
        }
        ChartValue::Null => None,
    }
}

/// `seriesOverlap.ts`'s `Number(pt[key])` + `Number.isFinite` gate: absent →
/// NaN (skipped), null → 0 (kept — JS `Number(null) === 0`).
fn finite_coercion(v: Option<&ChartValue>) -> Option<f64> {
    let n = match v {
        None => f64::NAN,
        Some(ChartValue::Null) => 0.0,
        Some(ChartValue::Number(n)) => *n,
        Some(ChartValue::Text(s)) => js_number(s),
    };
    n.is_finite().then_some(n)
}

/// Mirror of `LogScaleHint` (`{ use, domainMin }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogScaleHint {
    /// React `use`.
    pub use_log: bool,
    /// React `domainMin`.
    pub domain_min: f64,
}

/// `transform.ts`'s `computeLogScaleHint`, arm by arm (the module docs own the
/// full-file attribution to T182): two-plus series, no negatives, a positive
/// max, and a >10x max/min-positive spread.
pub fn compute_log_scale_hint(data: &[ChartDataPoint], series_keys: &[String]) -> LogScaleHint {
    let off = LogScaleHint {
        use_log: false,
        domain_min: 1.0,
    };
    if series_keys.len() < 2 {
        return off;
    }
    let mut global_max = f64::NEG_INFINITY;
    let mut min_positive = f64::INFINITY;
    let mut has_negative = false;
    for key in series_keys {
        for point in data {
            let Some(v) = to_number(point.get(key).unwrap_or(&ChartValue::Null)) else {
                continue; // toNumber's null skip
            };
            if v < 0.0 {
                has_negative = true; // NaN fails this in JS and Rust alike
            }
            if v > global_max {
                global_max = v;
            }
            if v > 0.0 && v < min_positive {
                min_positive = v;
            }
        }
    }
    if has_negative || global_max <= 0.0 || min_positive.is_infinite() {
        return off;
    }
    if global_max / min_positive < 10.0 {
        return off;
    }
    let domain_min = 1.0_f64.max(10.0_f64.powf(min_positive.log10().floor()));
    LogScaleHint {
        use_log: true,
        domain_min,
    }
}

/// `transform.ts`'s `mapToLogScale`: clone each point, stash the original
/// under `__orig__${key}` (the slot T136's tooltip reads), and rewrite the
/// slot as `log10(max(v, domainMin))` — with JS `Math.max` NaN semantics
/// preserved.
pub fn map_to_log_scale(
    data: &[ChartDataPoint],
    series_keys: &[String],
    domain_min: f64,
) -> Vec<ChartDataPoint> {
    data.iter()
        .map(|point| {
            let mut clone = point.clone();
            for key in series_keys {
                let raw = point.get(key).unwrap_or(&ChartValue::Null);
                let Some(v) = to_number(raw) else {
                    continue; // v == null → untouched
                };
                clone.insert(format!("{ORIG_PREFIX}{key}"), ChartValue::Number(v));
                let clamped = if v.is_nan() {
                    f64::NAN // Math.max(NaN, d) === NaN; Rust's f64::max would keep d
                } else {
                    v.max(domain_min)
                };
                clone.insert(key.clone(), ChartValue::Number(clamped.log10()));
            }
            clone
        })
        .collect()
}

/// `colors.ts`'s `STROKE_DASH_PATTERNS` as on/off point lengths (`undefined`
/// is solid).
pub const STROKE_DASH_PATTERNS: [Option<&'static [f32]>; 6] = [
    None,                        // undefined — solid
    Some(&[8.0, 4.0]),           // '8 4' dashed
    Some(&[2.0, 4.0]),           // '2 4' dotted
    Some(&[8.0, 4.0, 2.0, 4.0]), // '8 4 2 4' dash-dot
    Some(&[12.0, 4.0]),          // '12 4' long dash
    Some(&[4.0, 4.0]),           // '4 4' short dash
];

/// Mark overlapping lines using the chart's finite-value interpretation.
pub fn build_overlap_dash_map(
    data: &[ChartDataPoint],
    y_axes: &[String],
) -> BTreeMap<String, Option<&'static [f32]>> {
    dash_map(data, y_axes, &STROKE_DASH_PATTERNS, |row, key| {
        finite_coercion(row.get(key))
    })
}

// ---- The format seams (lib/chart/format.ts, T079) -----------------------------

/// The three `lib/chart/format.ts` entry points this engine calls, injectable
/// (T079 ports the file; tests and callers wire their own). The defaults are
/// lean line-by-line slices that keep React's arm structure.
#[derive(Clone)]
pub struct FormatSeams {
    /// `formatCompact` — the Y tick formatter (and `logTickFormatter`'s inner
    /// call) plus the tooltip values.
    pub format_compact: Rc<dyn Fn(f64) -> String>,
    /// `formatAxisTick` — the categorical X tick formatter.
    pub format_axis_tick: Rc<dyn Fn(&ChartValue) -> String>,
    /// `formatEpochMs` — the time-domain X tick formatter.
    pub format_epoch_ms: Rc<dyn Fn(f64) -> String>,
}

impl Default for FormatSeams {
    fn default() -> Self {
        Self {
            format_compact: Rc::new(lean_format_compact),
            format_axis_tick: Rc::new(lean_format_axis_tick),
            format_epoch_ms: Rc::new(lean_format_epoch_ms),
        }
    }
}

/// The renderer uses Rust precision formatting, including ties to even.
fn lean_format_compact(v: f64) -> String {
    crate::support::chart_format::compact_with(v, |value, digits| format!("{value:.digits$}"))
}

/// Lean `formatNumber`: integers via `String(n)` — no `toLocaleString`
/// grouping in the slice — and fractions rounded to ≤2 decimals, trailing
/// zeros trimmed.
fn lean_format_number(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 {
        return js_string(v);
    }
    let mut s = format!("{:.2}", v);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// Lean `formatEpochMs`: the `HH:mm:ss` clock, read in UTC (no host locale
/// clock in the engine); a non-finite timestamp spells JS's NaN arms.
fn lean_format_epoch_ms(ts: f64) -> String {
    if !ts.is_finite() {
        return "NaN:NaN:NaN".to_string();
    }
    let secs = ts.div_euclid(1000.0).rem_euclid(86_400.0);
    let h = secs.div_euclid(3600.0);
    let m = secs.rem_euclid(3600.0).div_euclid(60.0);
    let s = secs.rem_euclid(60.0);
    format!("{h:02.0}:{m:02.0}:{s:02.0}")
}

/// Lean `formatAxisTick`: null → `''`, numbers through the epoch window as
/// clock time else `formatNumber`, strings truncated at 20 chars (Unicode
/// scalars, not JS UTF-16 units — the deviation class T136 counted).
fn lean_format_axis_tick(v: &ChartValue) -> String {
    match v {
        ChartValue::Null => String::new(),
        ChartValue::Number(n) => {
            if crate::support::chart_format::is_epoch_ms(*n) {
                lean_format_epoch_ms(*n)
            } else {
                lean_format_number(*n)
            }
        }
        ChartValue::Text(s) => crate::support::chart_format::axis_label(s),
    }
}

/// The lean `getColorPalette` (T352 owns `colors.ts` and its fixed-hex
/// palettes): one kit-token series palette for every scheme name — the same
/// "series colours are data, chrome is CSS variables" split React's file
/// documents, read from kit semantic colours so no new raw colour is spelled.
/// Shared with the bar engine (T192): both engines' `colors[i % colors.length]`
/// read the same five-colour kit palette, so the slice is `pub`.
pub fn series_palette(k: &Kit) -> [rune::Color; 5] {
    [
        k.c.info.fg,
        k.c.success.fg,
        k.c.warning.fg,
        k.c.danger.fg,
        k.c.text_accent,
    ]
}

// ---- The geometry plan --------------------------------------------------------

/// One Y axis tick: the axis-space value and its formatted label.
#[derive(Clone, Debug, PartialEq)]
pub struct YTick {
    pub value: f64,
    pub label: String,
}

/// One X axis tick: the data row whose band shows it, and its label.
#[derive(Clone, Debug, PartialEq)]
pub struct XTick {
    pub row: usize,
    pub label: String,
}

/// The recharts default domain, lean: `[0, max]` for non-negative data,
/// `[min, 0]` for non-positive, `[min, max]` across zero; flat data widens by
/// one; no data is an honest `[0, 1]` frame. Shared with the bar engine
/// (T192): both charts ride recharts' default Y domain, so the slice is
/// `pub` and the bar engine imports it instead of forking it.
pub fn lean_y_domain(values: &[f64]) -> [f64; 2] {
    if values.is_empty() {
        return [0.0, 1.0];
    }
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if max == min {
        return [min, min + 1.0];
    }
    if min >= 0.0 {
        [0.0, max]
    } else if max <= 0.0 {
        [min, 0.0]
    } else {
        [min, max]
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

/// Cut a polyline into the dash pattern's on-runs: the port of SVG
/// `strokeDasharray` (Rune strokes have no dash of their own), so the overlap
/// patterns actually paint.
pub fn dashed_segments(points: &[[f32; 2]], pattern: &[f32]) -> Vec<Vec<[f32; 2]>> {
    let pattern: Vec<f32> = pattern.iter().copied().filter(|l| *l > 0.0).collect();
    let mut out = Vec::new();
    if pattern.is_empty() || points.len() < 2 {
        return out;
    }
    let mut run: Vec<[f32; 2]> = Vec::new();
    let mut on = true;
    let mut leg = 0usize;
    let mut step = pattern[0];
    for pair in points.windows(2) {
        let (mut a, b) = (pair[0], pair[1]);
        let mut left = dist(a, b);
        while left > 1e-6 {
            if step >= left {
                if on {
                    if run.last() != Some(&a) {
                        run.push(a);
                    }
                    run.push(b);
                }
                step -= left;
                left = 0.0;
            } else {
                let t = step / left;
                let cut = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                if on {
                    if run.last() != Some(&a) {
                        run.push(a);
                    }
                    run.push(cut);
                    if run.len() >= 2 {
                        out.push(std::mem::take(&mut run));
                    }
                }
                a = cut;
                left -= step;
                on = !on;
                leg = (leg + 1) % pattern.len();
                step = pattern[leg];
            }
        }
    }
    if on && run.len() >= 2 {
        out.push(run);
    }
    out
}

/// Hidden series still contribute to the domain. Hiding a line therefore
/// does not move the other lines or change the log-scale decision.
pub(super) struct SeriesData {
    pub chart_data: Vec<ChartDataPoint>,
    pub log_hint: LogScaleHint,
    pub x_key: String,
    pub values: Vec<f64>,
}

impl SeriesData {
    pub fn new(data: &[ChartDataPoint], config: &ChartConfig) -> Self {
        let axes = &config.y_axes;
        let log_hint = compute_log_scale_hint(data, axes);
        let chart_data = if log_hint.use_log {
            map_to_log_scale(data, axes, log_hint.domain_min)
        } else {
            data.to_vec()
        };
        let x_key = config.x_axis.clone().unwrap_or_else(|| "__index".into());
        let values = axes
            .iter()
            .flat_map(|key| {
                chart_data
                    .iter()
                    .filter_map(move |row| row.get(key).and_then(to_number))
            })
            .filter(|v| v.is_finite())
            .collect();
        Self {
            chart_data,
            log_hint,
            x_key,
            values,
        }
    }
}

/// Format a drawable point for the label layer. A log-scaled row holds
/// the exponent, while ordinary text retains the user's original spelling.
pub(super) fn value_label(value: &ChartValue, use_log: bool, seams: &FormatSeams) -> String {
    if use_log {
        return (seams.format_compact)(10.0_f64.powf(to_number(value).unwrap_or(f64::NAN)));
    }
    match value {
        ChartValue::Text(s) => s.clone(),
        ChartValue::Number(n) => js_string(*n),
        ChartValue::Null => String::new(),
    }
}
