//! Lines use a rounded Y domain only on linear, categorical axes.
//! Time-domain charts omit both regular and active dots. Labels are
//! anchored at the top of the row band below the shared hit layer.

use crate::ui::layout::Flexible;
use rune::{col, el, row, text, Align, El, LineCap, Shape};
use std::collections::BTreeSet;

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderer, ChartType, ChartValue, PlaceholderChartRenderer,
};

use super::cartesian::{frame_keys, FrameKeys, Series};
use super::plot::{layer, path_shape, paths};
use super::plot::{ChartPlan, PlanFn, PlotSeries, Renderer, XAxis};
pub use super::series::FormatSeams;
use super::series::{lean_y_domain, value_label, SeriesData};
use rune_kit::Kit;

frame_keys!("line-chart");
pub const DOTS_KEY: &str = "line-chart-dots";
pub const ACTIVE_DOTS_KEY: &str = "line-chart-active-dots";
pub const VALUES_KEY: &str = "line-chart-values";
pub const VALUES_BAND_PREFIX: &str = "line-chart-values-band-";
pub const VALUE_PREFIX: &str = "line-chart-value-";

/// React `dot` `r`.
const DOT_R: f32 = 3.0;
/// React `activeDot` `r`.
const ACTIVE_DOT_R: f32 = 5.0;

/// Five-tick categorical Line axis. Recharts 3.10.1's default lower bound
/// includes zero for positive data, but its upper `auto` is the data maximum
/// even when negative. Snap the step, anchor at zero or a near-midpoint
/// multiple, and pad until four intervals cover the data. Avoid guessing
/// extrema when ordinary finite double arithmetic cannot resolve the steps.
fn categorical_linear_y_domain(values: &[f64]) -> Option<[f64; 2]> {
    let (&first, rest) = values.split_first()?;
    let (lo, hi) = rest
        .iter()
        .fold((first.min(0.0), first), |(l, h), &v| (l.min(v), h.max(v)));
    let nice = if lo == hi {
        if hi == 0.0 {
            return Some([0.0, 4.0]);
        }
        let unit = if hi.abs() < 1.0 {
            10.0_f64.powf(hi.abs().log10().floor())
        } else {
            1.0
        };
        let middle = (hi / unit).floor() * unit;
        [middle - 2.0 * unit, middle + 2.0 * unit]
    } else {
        let rough = (hi - lo) / 4.0;
        if !(1e-270..=1e270).contains(&rough) {
            return None;
        }
        let digits = rough.log10().floor() as i32 + 1;
        let quantum = 10.0_f64.powi(digits) * if digits == 1 { 0.1 } else { 0.05 };
        // Decimal arithmetic in the reference does not push exact integers a
        // tick up. Snap binary roundoff only within a few ulps of an integer.
        let near_integer = |v: f64| {
            let n = v.round();
            if (v - n).abs() <= 8.0 * f64::EPSILON * v.abs().max(1.0) {
                n
            } else {
                v
            }
        };
        let base = near_integer(rough / quantum).ceil();
        let mut found = None;
        for correction in 0..64 {
            let step = (base + f64::from(correction)) * quantum;
            let middle = if hi >= 0.0 {
                0.0
            } else {
                let units = (0.5 * lo + 0.5 * hi) / step;
                if !units.is_finite() || units.abs() >= (1_u64 << 48) as f64 {
                    return None;
                }
                near_integer(units).trunc() * step
            };
            let mut down = near_integer((middle - lo) / step).ceil();
            let mut up = near_integer((hi - middle) / step).ceil();
            let extra = 4.0 - down - up;
            if extra < 0.0 {
                continue;
            }
            if hi > 0.0 {
                up += extra;
            } else {
                down += extra;
            }
            found = Some([middle - down * step, middle + up * step]);
            break;
        }
        found?
    };
    (nice[0].is_finite() && nice[1].is_finite() && nice[0] < nice[1])
        .then_some([lo.min(nice[0]), hi.max(nice[1])])
}

#[derive(Clone, Debug)]
pub struct LineSeriesPlan {
    /// React `dataKey`.
    pub key: String,
    /// `colors[i % colors.length]` — the stroke, the dot fill and the label
    /// swatch all read it.
    pub color: rune::Color,
    /// `dashMap[yKey]` (the on/off lengths, `None` = solid).
    pub dash: Option<&'static [f32]>,
    /// `hiddenSeries.has(yKey)`.
    pub hidden: bool,
    /// Plot fractions per data row (`None` = the row has no drawable point —
    /// recharts' gap on null/NaN: no line segment, no dot, no label).
    pub points: Vec<Option<[f32; 2]>>,
    /// The `LabelList` text per row when `config.showValues` (`None` = no
    /// drawable point, or the toggle is off).
    pub labels: Vec<Option<String>>,
}

pub type LineChartPlan = ChartPlan<LineSeriesPlan>;

pub fn line_chart_plan(
    data: &[ChartDataPoint],
    config: &ChartConfig,
    hidden: &BTreeSet<String>,
    dark: bool,
    seams: &FormatSeams,
) -> LineChartPlan {
    let data = SeriesData::new(data, config);
    let y_domain = if config.time_domain.is_none() && !data.log_hint.use_log {
        categorical_linear_y_domain(&data.values).unwrap_or_else(|| lean_y_domain(&data.values))
    } else {
        lean_y_domain(&data.values)
    };

    let series = paths(&data, config, hidden, dark, y_domain)
        .map(|path| {
            let labels = path
                .points
                .iter()
                .zip(&data.chart_data)
                .map(|(position, row)| {
                    (config.show_values && position.is_some()).then(|| {
                        let value = row.get(&path.key).unwrap_or(&ChartValue::Null);
                        value_label(value, data.log_hint.use_log, seams)
                    })
                })
                .collect();
            LineSeriesPlan {
                key: path.key,
                color: path.color,
                hidden: path.hidden,
                dash: path.dash,
                points: path.points,
                labels,
            }
        })
        .collect();
    ChartPlan::new(data, series, y_domain, config, seams, XAxis::Configured)
}

fn dots_shape(plan: &LineChartPlan) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for series in plan.series.iter().filter(|s| !s.hidden) {
        for point in series.points.iter().flatten() {
            shape = shape.line(*point, *point, 2.0 * DOT_R, LineCap::Round, series.color);
        }
    }
    shape
}

/// The `activeDot`s at the hovered row: one `r: 5` disc per visible series
/// (React `activeDot={config.timeDomain ? false : { r: 5, ... }}` — the
/// caller gates the layer on the time domain).
fn active_dots_shape(plan: &LineChartPlan, index: usize) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for series in plan.series.iter().filter(|s| !s.hidden) {
        if let Some(point) = series.points.get(index).copied().flatten() {
            shape = shape.line(
                point,
                point,
                2.0 * ACTIVE_DOT_R,
                LineCap::Round,
                series.color,
            );
        }
    }
    shape
}

pub type LineChartRenderer = Renderer<LineSeriesPlan>;

pub fn renderer_factory<S: 'static>(
    engine: LineChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Line => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

fn values_overlay(plan: &LineChartPlan, k: &Kit) -> El {
    let mut overlay = row().key(VALUES_KEY).cover_parent();
    if plan.row_count == 0 || plan.series.is_empty() {
        return overlay;
    }
    let band = 1.0 / plan.row_count as f32;
    for r in 0..plan.row_count {
        let mut band_col = col()
            .key(format!("{VALUES_BAND_PREFIX}{r}"))
            .w_frac(band)
            .h_full()
            .justify_start(); // position="top": the labels ride the band's top
        for series in &plan.series {
            let label = if series.hidden {
                None
            } else {
                series.labels.get(r).cloned().flatten()
            };
            let slot_el = match label {
                Some(t) => text(t)
                    .key(format!("{VALUE_PREFIX}{r}-{}", series.key))
                    .w_full()
                    .font(k.ty.small) // LabelList fontSize: 11
                    .color(k.c.text_muted) // fill: var(--c-fg-secondary)
                    .align(Align::Center) // centred over the point's band
                    .wrap(),
                None => el().w_full(), // the empty slot keeps the geometry
            };
            band_col = band_col.child(slot_el);
        }
        overlay = overlay.child(band_col);
    }
    overlay
}

impl PlotSeries for LineSeriesPlan {
    const KEYS: FrameKeys = FRAME_KEYS;
    const PLAN: PlanFn<Self> = line_chart_plan;

    fn legend(&self) -> Series<'_> {
        Series {
            key: &self.key,
            color: self.color,
            hidden: self.hidden,
        }
    }

    fn set_color(&mut self, color: rune::Color) {
        self.color = color;
    }

    fn shape(&self, _k: &Kit) -> Shape {
        path_shape(&self.points, self.dash, self.color, None)
    }

    fn overlays(
        mut plot: El,
        plan: &LineChartPlan,
        config: &ChartConfig,
        hovered: Option<usize>,
        k: &Kit,
    ) -> El {
        if config.time_domain.is_none() {
            plot = plot.child(layer(DOTS_KEY, dots_shape(plan)));
            if let Some(row) = hovered {
                plot = plot.child(layer(ACTIVE_DOTS_KEY, active_dots_shape(plan, row)));
            }
        }
        if config.show_values {
            plot = plot.child(values_overlay(plan, k));
        }
        plot
    }
}
