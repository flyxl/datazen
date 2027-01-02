
use crate::ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use rune::{el, Align, LineCap, Shape};

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderContext, ChartRenderer, ChartType, ChartValue,
    PlaceholderChartRenderer,
};
pub use super::series::FormatSeams;
use super::cartesian::{chart_frame, plot_frame, y_axis_labels, X_AXIS_H};
use super::primitives::{
    grid_center, hit_raster, hit_target, layer, plain_tooltip_box, TOOLTIP_DX, TOOLTIP_DY,
};
use super::series::{entry_line, lean_y_domain, series_palette, slot_display, to_number};


pub const ROOT_KEY: &str = "scatter-chart";
pub const PLOT_ROW_KEY: &str = "scatter-chart-plot-row";
pub const PLOT_KEY: &str = "scatter-chart-plot";
pub const GRID_KEY: &str = "scatter-chart-grid";
pub const AXES_KEY: &str = "scatter-chart-axes";
pub const DOTS_KEY: &str = "scatter-chart-dots";
pub const CURSOR_KEY: &str = "scatter-chart-cursor";
pub const HIT_ZONE_KEY: &str = "scatter-chart-hit-zone";
pub const HIT_CELL_PREFIX: &str = "scatter-chart-hit-";
pub const Y_AXIS_KEY: &str = "scatter-chart-yaxis";
pub const X_AXIS_KEY: &str = "scatter-chart-xaxis";
pub const LEGEND_KEY: &str = "scatter-chart-legend";
pub const LEGEND_SWATCH_KEY: &str = "scatter-chart-legend-swatch";
pub const LEGEND_NAME_KEY: &str = "scatter-chart-legend-name";
pub const TOOLTIP_KEY: &str = "scatter-chart-tooltip";

const LEGEND_H: f32 = 22.0;
const SWATCH: f32 = 8.0;
const GRID_LINE_W: f32 = 1.0;
pub const NUM_TICKS: usize = 5;
pub const DOT_RADIUS: f32 = 0.02;
pub const DOT_GON_SIDES: usize = 16;
pub const HIT_GRID: usize = 16;
pub const HIT_RADIUS: f32 = 0.05;


#[derive(Clone, Debug, PartialEq)]
pub struct NumericTick {
    pub value: f64,
    pub label: String,
    pub frac: f32,
}

#[derive(Clone, Debug)]
pub struct ScatterChartPlan {
    pub data: Vec<ChartDataPoint>,
    pub x_key: String,
    pub y_key: Option<String>,
    pub x_domain: [f64; 2],
    pub y_domain: [f64; 2],
    pub points: Vec<Option<[f32; 2]>>,
    pub x_ticks: Vec<NumericTick>,
    pub y_ticks: Vec<NumericTick>,
    pub grid_xs: Vec<f32>,
    pub grid_ys: Vec<f32>,
    pub row_count: usize,
    pub color: rune::Color,
    pub legend_name: String,
}

pub fn scatter_chart_plan(
    data: &[ChartDataPoint],
    config: &ChartConfig,
    dark: bool,
    seams: &FormatSeams,
) -> ScatterChartPlan {
    let x_key = config.x_axis.clone().unwrap_or_else(|| "__index".into());
    let y_key = config.y_axes.first().cloned();

    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for point in data {
        if let Some(v) =
            to_number(point.get(&x_key).unwrap_or(&ChartValue::Null)).filter(|v| v.is_finite())
        {
            xs.push(v);
        }
        if let Some(v) = y_key
            .as_deref()
            .and_then(|key| to_number(point.get(key).unwrap_or(&ChartValue::Null)))
            .filter(|v| v.is_finite())
        {
            ys.push(v);
        }
    }
    let x_domain = lean_y_domain(&xs);
    let y_domain = lean_y_domain(&ys);
    let x_span = x_domain[1] - x_domain[0];
    let y_span = y_domain[1] - y_domain[0];

    let points = data
        .iter()
        .map(|point| {
            let x = to_number(point.get(&x_key).unwrap_or(&ChartValue::Null))
                .filter(|v| v.is_finite())?;
            let y = y_key
                .as_deref()
                .and_then(|key| to_number(point.get(key).unwrap_or(&ChartValue::Null)))
                .filter(|v| v.is_finite())?;
            Some([
                ((x - x_domain[0]) / x_span) as f32,
                (1.0 - (y - y_domain[0]) / y_span) as f32,
            ])
        })
        .collect();

    let x_ticks: Vec<NumericTick> = (0..NUM_TICKS)
        .map(|t| {
            let f = t as f64 / (NUM_TICKS - 1) as f64;
            let value = x_domain[0] + x_span * f;
            NumericTick {
                value,
                label: (seams.format_compact)(value),
                frac: f as f32,
            }
        })
        .collect();
    let y_ticks: Vec<NumericTick> = (0..NUM_TICKS)
        .map(|t| {
            let f = t as f64 / (NUM_TICKS - 1) as f64;
            let value = y_domain[1] - y_span * f;
            NumericTick {
                value,
                label: (seams.format_compact)(value),
                frac: f as f32,
            }
        })
        .collect();
    let grid_xs: Vec<f32> = x_ticks.iter().map(|t| t.frac).collect();
    let grid_ys: Vec<f32> = y_ticks.iter().map(|t| t.frac).collect();

    let k = kit(dark);
    let color = series_palette(k)[0];
    let legend_name = y_key.clone().unwrap_or_default();

    ScatterChartPlan {
        data: data.to_vec(),
        x_key,
        y_key,
        x_domain,
        y_domain,
        points,
        x_ticks,
        y_ticks,
        grid_xs,
        grid_ys,
        row_count: data.len(),
        color,
        legend_name,
    }
}


pub fn gon(center: [f32; 2], radius: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
        })
        .collect()
}

fn dots_shape(plan: &ScatterChartPlan) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for point in plan.points.iter().flatten() {
        shape = shape.fill(gon(*point, DOT_RADIUS, DOT_GON_SIDES), plan.color);
    }
    shape
}

fn cursor_shape(point: [f32; 2], k: &Kit) -> Shape {
    Shape::new()
        .view_box(1.0, 1.0)
        .line(
            [point[0], 0.0],
            [point[0], 1.0],
            GRID_LINE_W,
            LineCap::Butt,
            k.c.border_base,
        )
        .line(
            [0.0, point[1]],
            [1.0, point[1]],
            GRID_LINE_W,
            LineCap::Butt,
            k.c.border_base,
        )
}


fn tooltip_lines(plan: &ScatterChartPlan, index: usize) -> Vec<String> {
    if !plan.points.get(index).and_then(|p| p.as_ref()).is_some() {
        return Vec::new();
    }
    let point = &plan.data[index];
    let mut lines = vec![entry_line(&plan.x_key, slot_display(point, &plan.x_key))];
    if let Some(key) = &plan.y_key {
        lines.push(entry_line(key, slot_display(point, key)));
    }
    lines
}

pub fn dot_at(plan: &ScatterChartPlan, x: f32, y: f32) -> Option<usize> {
    let r2 = HIT_RADIUS * HIT_RADIUS;
    let mut best: Option<(usize, f64)> = None;
    for (row, point) in plan.points.iter().enumerate() {
        let Some([px, py]) = point else { continue };
        let dx = x - px;
        let dy = y - py;
        let dist2 = dx as f64 * dx as f64 + dy as f64 * dy as f64;
        if dist2 > r2 as f64 {
            continue;
        }
        if best.map(|(_, d)| dist2 < d).unwrap_or(true) {
            best = Some((row, dist2));
        }
    }
    best.map(|(row, _)| row)
}

#[allow(clippy::too_many_arguments)]
fn hit_cell<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    plan: &ScatterChartPlan,
    r: usize,
    c: usize,
    hovered: Option<usize>,
    k: &Kit,
    state: &Rc<RefCell<EngineState>>,
) -> El {
    let centre = grid_center::<HIT_GRID>(r, c);
    let owner = dot_at(plan, centre[0], centre[1]);
    let hover_state = Rc::clone(state);
    let mut cell = hit_target(
        ctx,
        format!("{HIT_CELL_PREFIX}{r}-{c}"),
        owner,
        move |_s| hover_state.borrow_mut().hovered = owner,
    );
    if hovered.is_some() && owner == hovered {
        let lines = tooltip_lines(plan, hovered.unwrap_or(0));
        if !lines.is_empty() {
            cell = cell.child(
                plain_tooltip_box(TOOLTIP_KEY, lines.into_iter(), k)
                    .absolute(TOOLTIP_DX, TOOLTIP_DY),
            );
        }
    }
    cell
}


#[derive(Default)]
struct EngineState {
    hovered: Option<usize>,
}

#[derive(Clone)]
pub struct ScatterChartRenderer {
    pub(super) palette: Option<super::NamedPalette>,
    state: Rc<RefCell<EngineState>>,
    seams: FormatSeams,
}

impl ScatterChartRenderer {
    pub fn new() -> Self {
        Self {
            palette: None,
            state: Rc::new(RefCell::new(EngineState::default())),
            seams: FormatSeams::default(),
        }
    }

    pub fn format_compact(mut self, f: Rc<dyn Fn(f64) -> String>) -> Self {
        self.seams.format_compact = f;
        self
    }

    pub fn hovered_point(&self) -> Option<usize> {
        self.state.borrow().hovered
    }
}

impl Default for ScatterChartRenderer {
    fn default() -> Self {
        Self::new()
    }
}

pub fn renderer_factory<S: 'static>(
    engine: ScatterChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Scatter => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

impl<S: 'static> ChartRenderer<S> for ScatterChartRenderer {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        let k = kit(ctx.dark);
        let hovered = self.state.borrow().hovered;
        let mut plan = scatter_chart_plan(ctx.data, ctx.config, ctx.dark, &self.seams);
        if let Some(palette) = &self.palette {
            plan.color = palette.at(0);
        }
        let hovered = hovered.filter(|i| plan.points.get(*i).and_then(|p| p.as_ref()).is_some());
        build_el(ctx, &plan, hovered, k, &self.state)
    }
}

fn build_el<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    plan: &ScatterChartPlan,
    hovered: Option<usize>,
    k: &Kit,
    state: &Rc<RefCell<EngineState>>,
) -> El {
    let y_axis = y_axis_labels(
        Y_AXIS_KEY,
        plan.y_ticks.iter().map(|tick| tick.label.as_str()),
        k,
    );

    let mut plot = plot_frame(
        PLOT_KEY,
        GRID_KEY,
        AXES_KEY,
        &plan.grid_xs,
        &plan.grid_ys,
        k,
        ctx.config.show_grid,
    )
    .child(layer(DOTS_KEY, dots_shape(plan)));
    if let Some(row) = hovered {
        if let Some(Some(point)) = plan.points.get(row) {
            plot = plot.child(layer(CURSOR_KEY, cursor_shape(*point, k)));
        }
    }

    let clear_state = Rc::clone(state);
    let zone = el().key(HIT_ZONE_KEY).cover_parent().on_hover_change(
        move |_s: &mut S, inside: bool, tx: &mut Tx| {
            if !inside {
                clear_state.borrow_mut().hovered = None;
                tx.instant();
            }
        },
    );
    plot = plot.child(hit_raster::<HIT_GRID>(zone, ROOT_KEY, |r, c| {
        hit_cell(ctx, plan, r, c, hovered, k, state)
    }));

    let mut x_axis = row().key(X_AXIS_KEY).h(X_AXIS_H).flex_width();
    let boundaries: Vec<f32> = (0..=NUM_TICKS)
        .map(|i| match i {
            0 => 0.0,
            i if i == NUM_TICKS => 1.0,
            i => (plan.x_ticks[i - 1].frac + plan.x_ticks[i].frac) * 0.5,
        })
        .collect();
    for (t, tick) in plan.x_ticks.iter().enumerate() {
        let width = boundaries[t + 1] - boundaries[t];
        x_axis = x_axis.child(
            k.muted_text(tick.label.clone(), k.ty.text_xsmall)
                .key(format!("{X_AXIS_KEY}-tick-{t}"))
                .w_frac(width)
                .align(Align::Center)
                .wrap(),
        );
    }
    let mut root = chart_frame(ROOT_KEY, PLOT_ROW_KEY, y_axis, plot, x_axis);

    if ctx.config.show_legend {
        root = root.child(
            row()
                .key(LEGEND_KEY)
                .h(LEGEND_H)
                .w_full()
                .center()
                .gap(SWATCH)
                .child(
                    el().key(LEGEND_SWATCH_KEY)
                        .w(SWATCH)
                        .h(SWATCH)
                        .radius(k.radius.sm)
                        .fill(plan.color),
                )
                .child(
                    text(plan.legend_name.clone())
                        .key(LEGEND_NAME_KEY)
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_strong),
                ),
        );
    }
    root
}
