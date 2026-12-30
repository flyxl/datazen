//! Filled area geometry, active points and interaction for the chart canvas.
//!
//! The shared axes, hit bands and series canvases occupy the same plot
//! rectangle. Each run uses fractional coordinates, a straight stroke and
//! a polygon closed along the baseline. Missing points split a run.
//!
//! Legend choices live in the shared engine state across frames. Hiding
//! a series changes its paint and tooltip presence while keeping the
//! original domain. Hit bands retain the source row index even on a
//! time axis. The active marker is a 16-sided polygon of radius 5.
//!
//! The `series` module owns value conversion, logarithmic transforms,
//! tick formats, and dash patterns. The area and line renderers both use
//! those transformations before constructing their distinct geometry.

use rune::{El, Shape};
use std::collections::BTreeSet;

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderer, ChartType, PlaceholderChartRenderer,
};

use super::cartesian::{frame_keys, FrameKeys, Series};
use super::plot::{ChartPlan, PlanFn, PlotSeries, Renderer, XAxis};

pub use super::plot::PathSeries as SeriesPlan;
use super::plot::{layer, path_shape, paths};
use super::series::SeriesData;
pub use super::series::{
    build_overlap_dash_map, compute_log_scale_hint, dashed_segments, js_string, lean_y_domain,
    map_to_log_scale, series_palette, to_number, FormatSeams, LogScaleHint, XTick, YTick,
    STROKE_DASH_PATTERNS,
};
use rune_kit::Kit;

frame_keys!("area-chart");
pub const DOTS_KEY: &str = "area-chart-active-dots";

/// React `fillOpacity`.
const FILL_OPACITY: f32 = 0.15;
/// React `activeDot` `r`.
const ACTIVE_DOT_R: f32 = 5.0;

pub type AreaChartPlan = ChartPlan<SeriesPlan>;

pub fn area_chart_plan(
    data: &[ChartDataPoint],
    config: &ChartConfig,
    hidden: &BTreeSet<String>,
    dark: bool,
    seams: &FormatSeams,
) -> AreaChartPlan {
    let data = SeriesData::new(data, config);
    let y_domain = lean_y_domain(&data.values);
    let series = paths(&data, config, hidden, dark, y_domain).collect();
    ChartPlan::new(data, series, y_domain, config, seams, XAxis::Configured)
}

/// A regular n-gon (the `activeDot` disc — Rune has no circle primitive).
fn gon(center: [f32; 2], radius: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
        })
        .collect()
}

/// The `activeDot`s at the hovered row: one `r: 5` disc per visible series.
fn dots_shape(plan: &AreaChartPlan, index: usize) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for series in plan.series.iter().filter(|s| !s.hidden) {
        if let Some([x, y]) = series.points.get(index).copied().flatten() {
            shape = shape.fill(gon([x, y], ACTIVE_DOT_R, 16), series.color);
        }
    }
    shape
}

pub type AreaChartRenderer = Renderer<SeriesPlan>;

pub fn renderer_factory<S: 'static>(
    engine: AreaChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Area => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

impl PlotSeries for SeriesPlan {
    const KEYS: FrameKeys = FRAME_KEYS;
    const PLAN: PlanFn<Self> = area_chart_plan;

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

    fn shape(&self, k: &Kit) -> Shape {
        path_shape(
            &self.points,
            self.dash,
            self.color,
            Some(k.alpha(self.color, FILL_OPACITY)),
        )
    }

    fn overlays(
        mut plot: El,
        plan: &AreaChartPlan,
        config: &ChartConfig,
        hovered: Option<usize>,
        _k: &Kit,
    ) -> El {
        if let (Some(row), None) = (hovered, config.time_domain) {
            plot = plot.child(layer(DOTS_KEY, dots_shape(plan, row)));
        }
        plot
    }
}
