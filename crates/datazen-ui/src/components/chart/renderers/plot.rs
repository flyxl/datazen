//! Shared state, data plan and paint order for Cartesian charts.

use rune::{canvas, Color, El, Shape};
use rune_kit::Kit;
use std::{cell::RefCell, collections::BTreeSet, marker::PhantomData, rc::Rc};

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderContext, ChartRenderer, ChartValue,
};
pub(super) use super::cartesian::ChartPlan;
use super::cartesian::{
    category_ticks, present_runs, x_fraction, x_tick_plan, y_fraction, y_tick_plan, EngineState,
    Frame, FrameKeys, Series,
};
use super::series::{
    build_overlap_dash_map, dashed_segments, series_palette, FormatSeams, SeriesData,
};
use crate::ui::kit::kit;

impl<T> ChartPlan<T> {
    pub(super) fn new(
        data: SeriesData,
        series: Vec<T>,
        y_domain: [f64; 2],
        config: &ChartConfig,
        seams: &FormatSeams,
        axis: XAxis,
    ) -> Self {
        let SeriesData {
            chart_data,
            log_hint,
            x_key,
            ..
        } = data;
        let (y_ticks, grid_ys) = y_tick_plan(y_domain, log_hint.use_log, seams);
        let (x_ticks, grid_xs) = match axis {
            XAxis::Configured => x_tick_plan(&chart_data, config, &x_key, seams),
            XAxis::Bands => category_ticks(&chart_data, &x_key, seams),
        };
        Self {
            row_count: chart_data.len(),
            multi_series: config.y_axes.len() > 1,
            chart_data,
            log_hint,
            x_key,
            series,
            y_domain,
            y_ticks,
            x_ticks,
            grid_xs,
            grid_ys,
        }
    }
}

/// Bar categories keep equal band widths even with a time domain.
pub(super) enum XAxis {
    Bands,
    Configured,
}

pub(super) type PlanFn<T> =
    fn(&[ChartDataPoint], &ChartConfig, &BTreeSet<String>, bool, &FormatSeams) -> ChartPlan<T>;

pub(super) trait PlotSeries: Sized {
    const KEYS: FrameKeys;
    const PLAN: PlanFn<Self>;

    fn legend(&self) -> Series<'_>;
    fn set_color(&mut self, color: Color);
    fn shape(&self, k: &Kit) -> Shape;
    fn overlays(
        plot: El,
        plan: &ChartPlan<Self>,
        config: &ChartConfig,
        hovered: Option<usize>,
        k: &Kit,
    ) -> El;
}

/// Each chart instance owns its interaction state. Factory clones retain it
/// across frames, but a legend change never leaks to another chart.
#[derive(Clone)]
pub struct Renderer<T> {
    series: PhantomData<fn() -> T>,
    pub(super) palette: Option<super::NamedPalette>,
    state: Rc<RefCell<EngineState>>,
    seams: FormatSeams,
}

impl<T> Renderer<T> {
    pub fn new() -> Self {
        Self {
            series: PhantomData,
            palette: None,
            state: Rc::new(RefCell::new(EngineState::default())),
            seams: FormatSeams::default(),
        }
    }

    /// Wire the T079 `formatCompact` port (or a test probe).
    pub fn format_compact(mut self, f: Rc<dyn Fn(f64) -> String>) -> Self {
        self.seams.format_compact = f;
        self
    }

    /// Wire the T079 `formatAxisTick` port (or a test probe).
    pub fn format_axis_tick(mut self, f: Rc<dyn Fn(&ChartValue) -> String>) -> Self {
        self.seams.format_axis_tick = f;
        self
    }

    /// Wire the T079 `formatEpochMs` port (or a test probe).
    pub fn format_epoch_ms(mut self, f: Rc<dyn Fn(f64) -> String>) -> Self {
        self.seams.format_epoch_ms = f;
        self
    }

    /// React `hiddenSeries`, as the engine keeps it.
    pub fn hidden_series(&self) -> BTreeSet<String> {
        self.state.borrow().hidden.clone()
    }

    /// recharts' `activeTooltipIndex`, as the engine keeps it.
    pub fn hovered_row(&self) -> Option<usize> {
        self.state.borrow().hovered
    }

    /// React `toggleSeries`: insert-or-remove in the hidden set.
    pub fn toggle_series(&self, data_key: &str) {
        self.state.borrow_mut().toggle_series(data_key);
    }
}

impl<T> Default for Renderer<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: 'static, T: PlotSeries> ChartRenderer<S> for Renderer<T> {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        let k = kit(ctx.dark);
        // Formatters may re-enter user code. Drop the RefCell borrow first.
        let (hidden, hovered) = {
            let state = self.state.borrow();
            (state.hidden.clone(), state.hovered)
        };
        let mut plan = T::PLAN(ctx.data, ctx.config, &hidden, ctx.dark, &self.seams);
        if let Some(palette) = &self.palette {
            for (slot, series) in plan.series.iter_mut().enumerate() {
                series.set_color(palette.at(slot));
            }
        }
        let hovered = hovered.filter(|i| *i < plan.row_count);
        let frame = Frame {
            keys: &T::KEYS,
            plan: &plan,
            hovered,
            seams: &self.seams,
        };
        let mut plot = frame.plot(k, ctx.config.show_grid);
        for series in &plan.series {
            let entry = series.legend();
            if !entry.hidden {
                let key = format!("{}{}", T::KEYS.series_prefix, entry.key);
                plot = plot.child(layer(key, series.shape(k)));
            }
        }
        // Labels and dots sit below the hit layer so they never intercept clicks.
        let plot = T::overlays(plot, &plan, ctx.config, hovered, k);
        frame.finish(ctx, k, &self.state, plan.series.iter().map(T::legend), plot)
    }
}

pub(super) fn layer(key: impl Into<String>, shape: Shape) -> El {
    canvas(shape)
        .key(key.into())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
}

/// One series' paint plan.
#[derive(Clone, Debug)]
pub struct PathSeries {
    /// React `dataKey`.
    pub key: String,
    /// `colors[i % colors.length]`.
    pub color: rune::Color,
    /// `dashMap[yKey]` (the on/off lengths, `None` = solid).
    pub dash: Option<&'static [f32]>,
    /// `hiddenSeries.has(yKey)`.
    pub hidden: bool,
    /// Plot fractions per data row (`None` = the row has no drawable point —
    /// recharts' gap on null/NaN).
    pub points: Vec<Option<[f32; 2]>>,
}

/// The two path-based charts share dash assignment and point positions.
/// Missing coordinates stay in the row index and split the stroke.
pub(super) fn paths<'a>(
    data: &'a SeriesData,
    config: &'a ChartConfig,
    hidden: &'a BTreeSet<String>,
    dark: bool,
    y_domain: [f64; 2],
) -> impl Iterator<Item = PathSeries> + 'a {
    let axes = &config.y_axes;
    let dashes = if axes.len() > 1 {
        build_overlap_dash_map(&data.chart_data, axes)
    } else {
        Default::default()
    };
    let palette = series_palette(kit(dark));
    let count = data.chart_data.len();
    axes.iter().enumerate().map(move |(i, key)| PathSeries {
        key: key.clone(),
        color: palette[i % palette.len()],
        dash: dashes.get(key).copied().flatten(),
        hidden: hidden.contains(key),
        points: data
            .chart_data
            .iter()
            .enumerate()
            .map(|(row, point)| {
                let x = x_fraction(row, point, &data.x_key, config, count)?;
                let y = y_fraction(point, key, y_domain)?;
                Some([x, y])
            })
            .collect(),
    })
}

/// Draw the optional fill immediately before each run's stroke.
pub(super) fn path_shape(
    points: &[Option<[f32; 2]>],
    dash: Option<&[f32]>,
    color: Color,
    fill: Option<Color>,
) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for run in present_runs(points) {
        if let Some(fill) = fill {
            let mut polygon = run.clone();
            polygon.push([run[run.len() - 1][0], 1.0]);
            polygon.push([run[0][0], 1.0]);
            shape = shape.fill(polygon, fill);
        }
        if let Some(pattern) = dash {
            for segment in dashed_segments(&run, pattern) {
                shape = shape.stroke(segment, 2.0, color);
            }
        } else {
            shape = shape.stroke(run, 2.0, color);
        }
    }
    shape
}
