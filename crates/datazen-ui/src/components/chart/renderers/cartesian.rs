//! Shared Cartesian coordinates, axes and interaction for area, bar and line charts.
//! Each renderer paints its series and overlays between the frame and the hit layer.

use crate::ui::kit::KitBorder;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{canvas, col, el, row, text, Align, Color, El, LineCap, Shape, Tx};
use rune_kit::Kit;

use super::super::chart_canvas::{ChartConfig, ChartDataPoint, ChartRenderContext, ChartValue};
use super::super::log_scale_tooltip::{
    chart_payload, format_entry, LogScaleTooltip, LogScaleTooltipEntry,
};
use super::series::{js_string, to_number, FormatSeams, LogScaleHint, XTick, YTick};

const Y_AXIS_W: f32 = 60.0;
const X_AXIS_H: f32 = 30.0;
const LEGEND_H: f32 = 22.0;
const LEGEND_GAP: f32 = 8.0;
const LEGEND_ENTRY_GAP: f32 = 4.0;
const SWATCH: f32 = 8.0;
const AXIS_LINE_W: f32 = 1.0;
const GRID_LINE_W: f32 = 1.0;
const GRID_OPACITY: f32 = 0.3;
const TOOLTIP_DX: f32 = 2.0;
const TOOLTIP_DY: f32 = 8.0;
const Y_TICKS: usize = 5;
const MAX_X_TICKS: usize = 8;

/// Public keys stay in the renderer modules so existing callers retain their selectors.
pub(super) struct FrameKeys {
    pub series_prefix: &'static str,
    pub root: &'static str,
    pub plot_row: &'static str,
    pub plot: &'static str,
    pub grid: &'static str,
    pub axes: &'static str,
    pub y_axis: &'static str,
    pub x_axis: &'static str,
    pub hit_zone: &'static str,
    pub hit_cell_prefix: &'static str,
    pub legend: &'static str,
    pub legend_item_prefix: &'static str,
    pub legend_swatch_prefix: &'static str,
    pub legend_label_prefix: &'static str,
    pub tooltip: &'static str,
}

/// Generate the public selectors and their frame bindings from a single root.
/// Per-chart layers (dots and value labels) keep their own selectors.
macro_rules! frame_keys {
    ($root:literal) => {
        /// Root of this chart's frame.
        pub const ROOT_KEY: &str = $root;
        /// The Y-axis + plot stack row.
        pub const PLOT_ROW_KEY: &str = concat!($root, "-plot-row");
        /// The plot itself — every canvas and the hit layer share its rect.
        pub const PLOT_KEY: &str = concat!($root, "-plot");
        /// The `CartesianGrid` canvas.
        pub const GRID_KEY: &str = concat!($root, "-grid");
        /// The axis frame canvas (recharts' axis lines).
        pub const AXES_KEY: &str = concat!($root, "-axes");
        /// One canvas per series: `{root}-series-{key}`.
        pub const SERIES_KEY_PREFIX: &str = concat!($root, "-series-");
        /// The pointer/press layer over the plot.
        pub const HIT_ZONE_KEY: &str = concat!($root, "-hit-zone");
        /// One hit cell per data row: `{root}-hit-{i}`.
        pub const HIT_CELL_PREFIX: &str = concat!($root, "-hit-");
        /// The Y-axis label column.
        pub const Y_AXIS_KEY: &str = concat!($root, "-yaxis");
        /// The X-axis label row.
        pub const X_AXIS_KEY: &str = concat!($root, "-xaxis");
        /// The legend (multiSeries only).
        pub const LEGEND_KEY: &str = concat!($root, "-legend");
        /// One entry per series: `{root}-legend-item-{key}` (+ `-swatch-`/`-label-`).
        pub const LEGEND_ITEM_PREFIX: &str = concat!($root, "-legend-item-");
        /// The swatch of legend entry `{key}`.
        pub const LEGEND_SWATCH_PREFIX: &str = concat!($root, "-legend-swatch-");
        /// The label of legend entry `{key}` (dims to 0.35 when hidden).
        pub const LEGEND_LABEL_PREFIX: &str = concat!($root, "-legend-label-");
        /// The plain (non-log) `<Tooltip>` content box.
        pub const TOOLTIP_KEY: &str = concat!($root, "-tooltip");

        const FRAME_KEYS: super::cartesian::FrameKeys = super::cartesian::FrameKeys {
            root: ROOT_KEY,
            series_prefix: SERIES_KEY_PREFIX,
            plot_row: PLOT_ROW_KEY,
            plot: PLOT_KEY,
            grid: GRID_KEY,
            axes: AXES_KEY,
            y_axis: Y_AXIS_KEY,
            x_axis: X_AXIS_KEY,
            hit_zone: HIT_ZONE_KEY,
            hit_cell_prefix: HIT_CELL_PREFIX,
            legend: LEGEND_KEY,
            legend_item_prefix: LEGEND_ITEM_PREFIX,
            legend_swatch_prefix: LEGEND_SWATCH_PREFIX,
            legend_label_prefix: LEGEND_LABEL_PREFIX,
            tooltip: TOOLTIP_KEY,
        };
    };
}
pub(super) use frame_keys;

/// Only these fields are shared by legends and tooltips. Points, rectangles
/// and value labels stay in each renderer's series plan.
pub(super) struct Series<'a> {
    pub key: &'a str,
    pub color: Color,
    pub hidden: bool,
}

#[derive(Default)]
pub(super) struct EngineState {
    pub hidden: BTreeSet<String>,
    pub hovered: Option<usize>,
}

impl EngineState {
    pub fn toggle_series(&mut self, key: &str) {
        if !self.hidden.remove(key) {
            self.hidden.insert(key.to_owned());
        }
    }
}

/// A row's X fraction: the band position `(i + 0.5) / n`, or the time-scale
/// position when `config.timeDomain` is set (out-of-domain rows are not drawn,
/// as recharts hides them).
pub(super) fn x_fraction(
    row: usize,
    point: &ChartDataPoint,
    x_key: &str,
    config: &ChartConfig,
    row_count: usize,
) -> Option<f32> {
    if row_count == 0 {
        return None;
    }
    let Some([d0, d1]) = config.time_domain else {
        return Some((row as f32 + 0.5) / row_count as f32);
    };
    let t = to_number(point.get(x_key).unwrap_or(&ChartValue::Null))?;
    if !t.is_finite() {
        return None;
    }
    if d1 <= d0 {
        return Some(0.5);
    }
    if t < d0 || t > d1 {
        return None;
    }
    Some(((t - d0) / (d1 - d0)) as f32)
}

/// A value's Y fraction (1 = the plot's bottom): NaN guards the layout (JS
/// would paint garbage); a flat domain centres.
pub(super) fn y_fraction(point: &ChartDataPoint, key: &str, domain: [f64; 2]) -> Option<f32> {
    let v = to_number(point.get(key).unwrap_or(&ChartValue::Null))?;
    if !v.is_finite() {
        return None;
    }
    let span = domain[1] - domain[0];
    let f = if span > 0.0 {
        (v - domain[0]) / span
    } else {
        0.5
    };
    Some((1.0 - f) as f32)
}

/// The X ticks (and their grid positions): `config.timeTicks` snapped to the
/// nearest band under a time domain, else every `ceil(n/8)`-th band — the
/// lean stand-in for recharts' auto interval.
pub(super) fn x_tick_plan(
    chart_data: &[ChartDataPoint],
    config: &ChartConfig,
    x_key: &str,
    seams: &FormatSeams,
) -> (Vec<XTick>, Vec<f32>) {
    let row_count = chart_data.len();
    let mut ticks = Vec::new();
    let mut xs = Vec::new();
    if let Some([d0, d1]) = config.time_domain {
        for v in &config.time_ticks {
            if !v.is_finite() || row_count == 0 {
                continue;
            }
            let f = if d1 > d0 {
                ((v - d0) / (d1 - d0)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            xs.push(f as f32);
            let row = (f * row_count as f64)
                .floor()
                .clamp(0.0, (row_count - 1) as f64) as usize;
            ticks.push(XTick {
                row,
                label: (seams.format_epoch_ms)(*v),
            });
        }
    } else {
        return category_ticks(chart_data, x_key, seams);
    }
    (ticks, xs)
}

pub(super) fn category_ticks(
    chart_data: &[ChartDataPoint],
    x_key: &str,
    seams: &FormatSeams,
) -> (Vec<XTick>, Vec<f32>) {
    let row_count = chart_data.len();
    let mut ticks = Vec::new();
    let mut xs = Vec::new();
    if row_count > 0 {
        let stride = row_count.div_ceil(MAX_X_TICKS);
        let mut ri = 0;
        while ri < row_count {
            let value = chart_data[ri].get(x_key);
            ticks.push(XTick {
                row: ri,
                label: (seams.format_axis_tick)(value.unwrap_or(&ChartValue::Null)),
            });
            xs.push((ri as f32 + 0.5) / row_count as f32);
            ri += stride;
        }
    }
    (ticks, xs)
}

/// The runs of drawable points (recharts breaks the line/area at nulls —
/// `connectNulls` stays false).
pub(super) fn present_runs(points: &[Option<[f32; 2]>]) -> Vec<Vec<[f32; 2]>> {
    let mut runs = Vec::new();
    let mut current: Vec<[f32; 2]> = Vec::new();
    for p in points {
        match p {
            Some(pt) => current.push(*pt),
            None => {
                if current.len() >= 2 {
                    runs.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
            }
        }
    }
    if current.len() >= 2 {
        runs.push(current);
    }
    runs
}

/// Y ticks are ordered from the maximum down. Logarithmic labels
/// show the underlying value at each grid line.
pub(super) fn y_tick_plan(
    y_domain: [f64; 2],
    use_log: bool,
    seams: &FormatSeams,
) -> (Vec<YTick>, Vec<f32>) {
    let span = y_domain[1] - y_domain[0];
    let y_ticks: Vec<YTick> = (0..Y_TICKS)
        .map(|t| {
            let value = y_domain[1] - span * t as f64 / (Y_TICKS - 1) as f64;
            let label = if use_log {
                (seams.format_compact)(10.0_f64.powf(value))
            } else {
                (seams.format_compact)(value)
            };
            YTick { value, label }
        })
        .collect();

    let grid_ys: Vec<f32> = (0..Y_TICKS)
        .map(|t| t as f32 / (Y_TICKS - 1) as f32)
        .collect();

    (y_ticks, grid_ys)
}

/// The `CartesianGrid`: the hairlines at the tick positions (React mounts it
/// always; `showGrid` false is `opacity: 0`, so the canvas stays and paints
/// nothing — the honest invisible grid).
fn grid_shape(xs: &[f32], ys: &[f32], k: &Kit, show_grid: bool) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    if show_grid {
        let c = k.alpha(k.c.border_base, GRID_OPACITY); // stroke + opacity 0.3
        for f in ys {
            shape = shape.line([0.0, *f], [1.0, *f], GRID_LINE_W, LineCap::Butt, c);
        }
        for f in xs {
            shape = shape.line([*f, 0.0], [*f, 1.0], GRID_LINE_W, LineCap::Butt, c);
        }
    }
    shape
}

/// The axis frame: recharts' `stroke="var(--c-edge)"` axis lines (the Y axis
/// at the plot's left, the X axis at its bottom) on the edge token.
fn axes_shape(k: &Kit) -> Shape {
    Shape::new()
        .view_box(1.0, 1.0)
        .line(
            [0.0, 0.0],
            [0.0, 1.0],
            AXIS_LINE_W,
            LineCap::Butt,
            k.c.border_base,
        )
        .line(
            [0.0, 1.0],
            [1.0, 1.0],
            AXIS_LINE_W,
            LineCap::Butt,
            k.c.border_base,
        )
}

/// recharts' default entry line: the name, its `' : '` separator, the value
/// (T136's join; a nameless entry is the value alone).
fn entry_line(entry: &LogScaleTooltipEntry) -> String {
    if entry.name.is_empty() {
        entry.value.clone()
    } else {
        format!("{} : {}", entry.name, entry.value)
    }
}

/// The plain `<Tooltip>`'s content box: React's `contentStyle` chrome on the
/// same token mapping T136 documented (surface-alt → `layer_01`, edge →
/// `border_base`, radius 6 → `radius.md`, fg → `text_strong`, 12px →
/// `text_xsmall`).
fn plain_tooltip_box(key: &'static str, entries: &[LogScaleTooltipEntry], k: &Kit) -> El {
    col()
        .key(key)
        .framed(k, k.radius.md, k.c.layer_01)
        .children(entries.iter().enumerate().map(|(i, entry)| {
            styled_text(entry_line(entry), k.ty.text_xsmall, k.c.text_strong)
                .key(format!("{key}-item-{i}"))
        }))
}

/// Everything one frame of the engine paints, computed before any element:
/// the memoised pipeline of the React component (logHint → chartData →
/// dashMap → geometry), observable without a runtime.
#[derive(Clone, Debug)]
pub struct ChartPlan<T> {
    /// `chartData`: `mapToLogScale`'s output when `log_hint.use_log`, else the
    /// input.
    pub chart_data: Vec<ChartDataPoint>,
    pub log_hint: LogScaleHint,
    /// `config.xAxis ?? '__index'`.
    pub x_key: String,
    /// `config.yAxes.length > 1` (the legend gate).
    pub multi_series: bool,
    pub series: Vec<T>,
    pub y_domain: [f64; 2],
    /// Top first (the first is the domain max).
    pub y_ticks: Vec<YTick>,
    pub x_ticks: Vec<XTick>,
    pub row_count: usize,
    /// Vertical grid line fractions (the X tick positions).
    pub grid_xs: Vec<f32>,
    /// Horizontal grid line fractions, top first (the Y tick positions).
    pub grid_ys: Vec<f32>,
}

pub(super) struct Frame<'a, T> {
    pub keys: &'static FrameKeys,
    pub plan: &'a ChartPlan<T>,
    pub hovered: Option<usize>,
    pub seams: &'a FormatSeams,
}

impl<T> Frame<'_, T> {
    /// Build the background canvases before the renderer adds its series.
    pub fn plot(&self, k: &Kit, show_grid: bool) -> El {
        el().key(self.keys.plot)
            .flex_pane()
            .child(
                canvas(grid_shape(
                    &self.plan.grid_xs,
                    &self.plan.grid_ys,
                    k,
                    show_grid,
                ))
                .key(self.keys.grid)
                .absolute(0.0, 0.0)
                .w_full()
                .h_full(),
            )
            .child(
                canvas(axes_shape(k))
                    .key(self.keys.axes)
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full(),
            )
    }

    fn tooltip<'s>(
        &self,
        index: usize,
        series: impl Iterator<Item = Series<'s>>,
        dark: bool,
        k: &Kit,
    ) -> El {
        let point = &self.plan.chart_data[index];
        let entries: Vec<_> = series
            .filter(|s| !s.hidden)
            .map(|series| {
                if self.plan.log_hint.use_log {
                    format_entry(
                        point.get(series.key).unwrap_or(&ChartValue::Null),
                        &ChartValue::Text(series.key.to_owned()),
                        &chart_payload(point),
                        &|v| (self.seams.format_compact)(v),
                    )
                } else {
                    LogScaleTooltipEntry {
                        name: series.key.to_owned(),
                        value: match point.get(series.key) {
                            Some(ChartValue::Text(s)) => s.clone(),
                            Some(ChartValue::Number(n)) => js_string(*n),
                            _ => String::new(), // null or absent
                        },
                    }
                }
            })
            .collect();
        let body = if self.plan.log_hint.use_log {
            LogScaleTooltip::new(&entries).build(dark)
        } else {
            plain_tooltip_box(self.keys.tooltip, &entries, k)
        };
        body.absolute(TOOLTIP_DX, TOOLTIP_DY)
    }

    /// The hit layer covers the painted series so labels cannot intercept clicks.
    pub fn finish<'s, S: 'static>(
        &self,
        ctx: &ChartRenderContext<'_, S>,
        k: &Kit,
        state: &Rc<RefCell<EngineState>>,
        series: impl Iterator<Item = Series<'s>> + Clone,
        mut plot: El,
    ) -> El {
        let row_count = self.plan.chart_data.len();
        let y_axis = col()
            .key(self.keys.y_axis)
            .w(Y_AXIS_W)
            .justify_between()
            .children(self.plan.y_ticks.iter().enumerate().map(|(t, tick)| {
                text(tick.label.clone())
                    .key(format!("{}-tick-{t}", self.keys.y_axis))
                    .w_full()
                    .align(Align::End) // right against the axis, as recharts lays it
                    .font(k.ty.text_xsmall) // tick fontSize: 12
                    .color(k.c.text_muted) // fill: var(--c-fg-secondary) (the kit's collapsed ink)
                    .wrap()
            }));

        // The hit layer: one 1/n band per row, over everything painted.
        let clear_state = Rc::clone(state);
        let mut zone = el()
            .key(self.keys.hit_zone)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .on_hover_change(move |_s: &mut S, inside: bool, tx: &mut Tx| {
                if !inside {
                    clear_state.borrow_mut().hovered = None;
                    tx.instant();
                }
            });
        for row in 0..row_count {
            let band = 1.0 / row_count as f32;
            zone = zone.child(
                self.hit_cell(ctx, row, state)
                    .children(
                        (self.hovered == Some(row))
                            .then(|| self.tooltip(row, series.clone(), ctx.dark, k)),
                    )
                    .w_frac(band)
                    .h_full(),
            );
        }
        plot = plot.child(zone);

        let mut root = crate::ui::layout::full_column(self.keys.root)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(
                row()
                    .key(self.keys.plot_row)
                    .flex_pane()
                    .child(y_axis)
                    .child(plot),
            );

        // ---- The X-axis row: under the plot area, beside the Y axis --------
        // (recharts lays the X axis inside the chart's plot frame, right of the
        // Y axis — the row keeps that alignment with a Y_AXIS_W shim.)
        let mut x_axis = row().key(self.keys.x_axis).h(X_AXIS_H).flex_width();
        for row in 0..row_count {
            let band = 1.0 / row_count as f32;
            match self.plan.x_ticks.iter().find(|t| t.row == row) {
                Some(tick) => {
                    x_axis = x_axis.child(
                        text(tick.label.clone())
                            .key(format!("{}-tick-{row}", self.keys.x_axis))
                            .w_frac(band)
                            .align(Align::Center) // centred in its band
                            .font(k.ty.text_xsmall) // tick fontSize: 12
                            .color(k.c.text_muted)
                            .wrap(),
                    );
                }
                None => x_axis = x_axis.child(el().w_frac(band)),
            }
        }
        root = root.child(row().child(el().w(Y_AXIS_W)).child(x_axis));

        // ---- The legend (multiSeries gate, as React mounts it) ----------------
        if self.plan.multi_series {
            root = root.child(self.legend_row::<S>(series, k, state));
        }
        root
    }

    fn hit_cell<S: 'static>(
        &self,
        ctx: &ChartRenderContext<'_, S>,
        row: usize,
        state: &Rc<RefCell<EngineState>>,
    ) -> El {
        let mut cell = el()
            .key(format!("{}{row}", self.keys.hit_cell_prefix))
            .a11y_hidden();
        let hover_state = Rc::clone(state);
        cell = cell.on_hover(move |_s: &mut S| {
            hover_state.borrow_mut().hovered = Some(row);
        });
        if let Some(on_click) = ctx.on_data_point_click.as_ref() {
            let on_click = Rc::clone(on_click);
            cell = cell.on_press(move |s: &mut S| on_click(s, row));
        }

        cell
    }

    fn legend_row<'s, S: 'static>(
        &self,
        series: impl Iterator<Item = Series<'s>>,
        k: &Kit,
        state: &Rc<RefCell<EngineState>>,
    ) -> El {
        let mut bar = row()
            .key(self.keys.legend)
            .h(LEGEND_H)
            .w_full()
            .center()
            .gap(LEGEND_GAP);
        for series in series {
            let toggle_state = Rc::clone(state);
            let key = series.key.to_owned();
            let item = crate::ui::button::hinted_action(
                format!("{}{key}", self.keys.legend_item_prefix),
                key.clone(),
            )
            .center()
            .gap(LEGEND_ENTRY_GAP)
            .radius(k.radius.sm)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .child(
                el().key(format!("{}{key}", self.keys.legend_swatch_prefix))
                    .w(SWATCH)
                    .h(SWATCH)
                    .radius(k.radius.sm)
                    .fill(series.color),
            )
            .child(
                text(key.clone())
                    .key(format!("{}{key}", self.keys.legend_label_prefix))
                    .font(k.ty.text_xsmall) // wrapperStyle fontSize: 12
                    .color(k.c.text_strong) // color: var(--c-fg, #eee)
                    .opacity(if series.hidden { 0.35 } else { 1.0 }), // the formatter's dimmed span
            )
            .on_press_tx(move |_s: &mut S, tx: &mut Tx| {
                toggle_state.borrow_mut().toggle_series(&key);
                tx.instant();
            });
            bar = bar.child(item);
        }
        bar
    }
}
