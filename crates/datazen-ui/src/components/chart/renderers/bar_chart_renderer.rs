//! Port of `packages/frontend/src/components/chart/renderers/BarChartRenderer.tsx` (T192).
//!
//! The React component is a `recharts` `<BarChart>` composition: the same
//! log-scale hint as the area engine (`computeLogScaleHint` → `mapToLogScale`,
//! stashing originals under `__orig__${key}`), a `useState<Set<string>>` that
//! hides series from the legend, and one `<Bar>` per Y axis — `fill` from the
//! colour palette, `radius={[3,3,0,0]}`, `hide`, and the per-Bar
//! `onClick(_, index)` that routes a data row — plus the `<CartesianGrid>`
//! hairlines, the two plain axes with their tick formatters, the `<Legend>`
//! that toggles, `<LogScaleTooltip>`/`<Tooltip>` content, and the
//! `<LabelList position="top">` the `showValues` toggle mounts.
//!
//! This is the second chart engine on the `ChartRenderer` seam
//! (`chart_canvas.rs`); the area engine (T166) landed first and this file
//! follows its shape line for line — the same plot frame, the same hit-band
//! routing, the same tooltip mounts — swapping the area polygons for bar
//! rectangles and adding the LabelList the area source does not have.
//!
//! ## What the React source does not have
//!
//! The family's task sketch mentions stacked/grouped modes, a horizontal
//! orientation, `maxBarSize` and a dash map: **the React file has none of
//! them** — no `stackId`, the default vertical layout, no `maxBarSize`, and
//! `<Bar>` carries no `strokeDasharray` (the area source's
//! `buildOverlapDashMap` arm is absent here). The port matches the source:
//! vertical grouped bars only; stacking, orientations and per-bar size caps
//! have nothing to port.
//!
//! ## How the recharts composition maps onto Rune
//!
//! * **Real geometry, not an approximation.** Each series paints its bars as
//!   `rune::Shape` rectangle fills written in the `view_box(1, 1)` fractions
//!   of the plot, so one shape stretches to whatever rect layout gives the
//!   plot. Grid hairlines and the axis frame are stroke/line ops. The bar
//!   rect model lives in [`BarChartPlan`] as pure data (`[x, y, w, h]`
//!   fractions per row), observable without a runtime.
//! * **The plot frame** is the area engine's flexbox rebuild of the recharts
//!   margin box: a 60pt Y-axis column (`justify_between` over the five
//!   ticks — recharts' default YAxis width), the growing plot stack, a 30pt
//!   X-axis row (recharts' default XAxis height) of per-band tick slots, and
//!   the 22pt legend row when `multiSeries`. Overlapping canvases stack
//!   through `.absolute(0.0, 0.0)` plus `.w_full().h_full()` — the shimmer
//!   overlay pattern — so grid, axes, every series, the value labels and the
//!   hit layer share one rect.
//!
//! ## The seams (the split discipline — shared with T166, not forked)
//!
//! | React import | owner | shape here |
//! |--------------|-------|------------|
//! | `computeLogScaleHint` / `mapToLogScale` (`lib/chart/transform.ts`) | T182 | `area_chart_renderer`'s [`compute_log_scale_hint`] / [`map_to_log_scale`] — imported, not re-ported (one seam family, both engines) |
//! | the Y domain + series slots' coercions | T166's lean slices | [`lean_y_domain`] / [`to_number`] / [`js_string`] / [`series_palette`] — imported from the area engine with shared-slice doc notes |
//! | `formatAxisTick` / `formatCompact` (`lib/chart/format.ts`) | T079 | [`FormatSeams`] — the area engine's injected `Rc<dyn Fn>` pair (the seam struct also carries `formatEpochMs`, which this source never imports: the Bar XAxis has no time-domain arm) |
//! | `getColorPalette` (`lib/chart/colors.ts`) | T352 | [`series_palette`] — the lean five-colour kit palette, shared with the area engine |
//! | `LogScaleTooltip` (T136, landed) | T136 | `super::super::log_scale_tooltip`'s `format_entry`/`build`, mounted by this engine |
//!
//! The Y/X tick model ([`YTick`]/[`XTick`]) is the area engine's, imported for
//! the same reason: it is the axis model, not an area-chart particular.
//!
//! ## Interaction (immediate mode)
//!
//! * The `useState<Set<string>>` becomes [`EngineState`] behind an
//!   `Rc<RefCell<..>>` shared by every clone of the engine: the legend entry's
//!   press calls React's insert-or-remove, and the app factory clones the same
//!   engine per build, so the set survives frames — the retained state React
//!   kept.
//! * recharts' per-`<Bar>` `onClick(_, index)` hands the **data row index**;
//!   that routes through one hit cell per row (`w_frac(1/n)` bands over the
//!   plot) whose press calls `on_dataPointClick(row_index)`. Hovering a cell
//!   sets the hovered row (recharts' tooltip `activeTooltipIndex`), the box
//!   mounts inside that cell, and leaving the chart clears it — the area
//!   engine's routing, verbatim.
//! * `cursor={onDataPointClick ? 'pointer' : undefined}` has no Rune
//!   counterpart (the same note T166 made).
//!
//! ## Keys
//!
//! | part | key |
//! |------|-----|
//! | root | `bar-chart` |
//! | plot row / plot stack | `bar-chart-plot-row` / `bar-chart-plot` |
//! | grid canvas / axes canvas | `bar-chart-grid` / `bar-chart-axes` |
//! | series canvas | `bar-chart-series-{key}` |
//! | values overlay / band / label | `bar-chart-values` / `bar-chart-values-band-{row}` / `bar-chart-value-{row}-{key}` |
//! | hit layer / hit cell *i* | `bar-chart-hit-zone` / `bar-chart-hit-{i}` |
//! | Y axis / Y tick *k* | `bar-chart-yaxis` / `bar-chart-yaxis-tick-{k}` |
//! | X axis / X tick *i* | `bar-chart-xaxis` / `bar-chart-xaxis-tick-{i}` |
//! | legend / item / swatch / label | `bar-chart-legend` / `bar-chart-legend-item-{key}` / `…-swatch-{key}` / `…-label-{key}` |
//! | the plain tooltip box | `bar-chart-tooltip` |
//! | the log-scale tooltip box | `chart-log-scale-tooltip` (T136's `CONTENT_KEY`) |
//!
//! ## Deliberate deviations
//!
//! * **Bar sizing, lean.** recharts computes bar sizes from `barCategoryGap`
//!   (default `'10%'`, the gap between categories) and `barGap` (default `4`,
//!   the pixel gap between same-category bars) against the measured band. In
//!   the fraction canvas the lean rule is: band `1/n` per row, the category's
//!   content is the band's 90% centred, and the `yAxes` series split the
//!   content into equal slots (hidden series keep theirs — recharts' legend
//!   toggle hides a series without relayout or rescaling, the behaviour T166
//!   pinned for the domain). The pixel `barGap` has no view-box counterpart:
//!   the slots abut exactly.
//! * `<Bar radius={[3,3,0,0]}>`'s 3pt rounded top corners are not painted —
//!   Rune's `Shape` has no rounded-rect primitive and a 3pt radius cannot live
//!   in `view_box(1, 1)` fractions. The rect geometry (x/y/w/h) is exact; the
//!   corner is the cosmetic traded, the same class of trade as T166's
//!   `monotone` spline.
//! * The `LabelList position="top"` mounts in the exact band and series slot
//!   its bar occupies, at the top of the band overlay — Rune's flexbox has no
//!   fraction-offset anchor for a text node (the area engine's tooltip-anchor
//!   deviation class), so the label rides the plot's top edge instead of each
//!   bar's own top. `fontSize: 11` reads `k.ty.small` (the kit's 11px face).
//! * A zero-value bar keeps its slot, its `Some([x, y0, w, 0])` rect and its
//!   `"0"` label but paints nothing (a zero-height fill is skipped).
//! * The zero baseline clamps to the plot when the domain does not contain
//!   zero (the flat-domain arms); recharts draws to the true zero line and
//!   lets the plot clip it.
//! * Y ticks are five quarter-domain values and X ticks every `ceil(n/8)`-th
//!   band — recharts' "nice" tick picking is not ported (T166's lean, same
//!   trade). `CartesianGrid`'s `strokeDasharray="3 3"` paints as solid
//!   hairlines (Rune strokes carry no dash); this source has no series dash
//!   array at all.
//! * The hit cells are `a11y_hidden` (a 1000-row chart would otherwise be a
//!   wall of buttons); the legend entries are real focusable buttons — T166's
//!   decision, kept.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{canvas, el, row, text, Align, El, Shape};

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderContext, ChartRenderer, ChartType, ChartValue,
    PlaceholderChartRenderer,
};
/// The family's `lib/chart/format.ts` seam struct (T079) — the area engine's,
/// re-exported so the bar engine's callers wire it through this module.
pub use super::area_chart_renderer::FormatSeams;
use super::area_chart_renderer::{
    compute_log_scale_hint, js_string, lean_y_domain, map_to_log_scale, series_palette, to_number,
    LogScaleHint, XTick, YTick,
};
use super::cartesian::{category_ticks, y_tick_plan, EngineState, Frame, FrameKeys, Series};
use crate::ui::kit::kit;
use rune_kit::Kit;

// ---- Keys -------------------------------------------------------------------

/// Root, recharts' `<BarChart>` frame.
pub const ROOT_KEY: &str = "bar-chart";
/// The Y-axis + plot stack row.
pub const PLOT_ROW_KEY: &str = "bar-chart-plot-row";
/// The plot itself — every canvas, the labels and the hit layer share its rect.
pub const PLOT_KEY: &str = "bar-chart-plot";
/// The `CartesianGrid` canvas.
pub const GRID_KEY: &str = "bar-chart-grid";
/// The axis frame canvas (recharts' axis lines).
pub const AXES_KEY: &str = "bar-chart-axes";
/// One canvas per series: `bar-chart-series-{key}`.
pub const SERIES_KEY_PREFIX: &str = "bar-chart-series-";
/// The `LabelList` overlay (React 93-101, `config.showValues`).
pub const VALUES_KEY: &str = "bar-chart-values";
/// One band column per data row inside the overlay: `…-band-{row}`.
pub const VALUES_BAND_PREFIX: &str = "bar-chart-values-band-";
/// One value label per row/series: `bar-chart-value-{row}-{key}`.
pub const VALUE_PREFIX: &str = "bar-chart-value-";
/// The pointer/press layer over the plot.
pub const HIT_ZONE_KEY: &str = "bar-chart-hit-zone";
/// One hit cell per data row: `bar-chart-hit-{i}`.
pub const HIT_CELL_PREFIX: &str = "bar-chart-hit-";
/// The Y-axis label column.
pub const Y_AXIS_KEY: &str = "bar-chart-yaxis";
/// The X-axis label row.
pub const X_AXIS_KEY: &str = "bar-chart-xaxis";
/// The legend (multiSeries only).
pub const LEGEND_KEY: &str = "bar-chart-legend";
/// One entry per series: `bar-chart-legend-item-{key}` (+ `-swatch-`/`-label-`).
pub const LEGEND_ITEM_PREFIX: &str = "bar-chart-legend-item-";
/// The swatch of legend entry `{key}`.
pub const LEGEND_SWATCH_PREFIX: &str = "bar-chart-legend-swatch-";
/// The label of legend entry `{key}` (dims to 0.35 when hidden).
pub const LEGEND_LABEL_PREFIX: &str = "bar-chart-legend-label-";
/// The plain (non-log) `<Tooltip>` content box.
pub const TOOLTIP_KEY: &str = "bar-chart-tooltip";

const FRAME_KEYS: FrameKeys = FrameKeys {
    root: ROOT_KEY,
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

/// recharts' `barCategoryGap` default `'10%'` — the gap between categories,
/// as a share of the band (each category's bars span the centred 90%).
const BAR_CATEGORY_GAP: f32 = 0.10;

// ---- The geometry plan ---------------------------------------------------------

/// One series' paint plan.
#[derive(Clone, Debug)]
pub struct BarSeriesPlan {
    /// React `dataKey`.
    pub key: String,
    /// `colors[i % colors.length]`.
    pub color: rune::Color,
    /// `hiddenSeries.has(yKey)`.
    pub hidden: bool,
    /// The bar rectangles as `[x, y, w, h]` view-box fractions, one per data
    /// row (`None` = the row has no drawable value — recharts paints no bar
    /// for null/NaN). A zero value keeps a zero-height rect: the slot and the
    /// label stay, the fill does not.
    pub rects: Vec<Option<[f32; 4]>>,
    /// The `LabelList` text per row when `config.showValues` (`None` = no bar
    /// to label, or the toggle is off).
    pub labels: Vec<Option<String>>,
}

/// Everything one frame of the engine paints, computed before any element:
/// the memoised pipeline of the React component (logHint → chartData → bar
/// geometry), observable without a runtime.
#[derive(Clone, Debug)]
pub struct BarChartPlan {
    /// `chartData`: `mapToLogScale`'s output when `log_hint.use_log`, else the
    /// input.
    pub chart_data: Vec<ChartDataPoint>,
    pub log_hint: LogScaleHint,
    /// `config.xAxis ?? '__index'`.
    pub x_key: String,
    /// `config.yAxes.length > 1` (the legend gate).
    pub multi_series: bool,
    pub series: Vec<BarSeriesPlan>,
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

/// The engine's whole plan for one frame: the React component's memo chain
/// (`logHint` → `chartData` → `<Bar>` geometry → `<LabelList>` text), as pure
/// data. The lean slices the chain reads are the area engine's, imported —
/// see the seams table in the module docs.
pub fn bar_chart_plan(
    data: &[ChartDataPoint],
    config: &ChartConfig,
    hidden: &BTreeSet<String>,
    dark: bool,
    seams: &FormatSeams,
) -> BarChartPlan {
    let y_axes = &config.y_axes;
    let multi_series = y_axes.len() > 1;
    let log_hint = compute_log_scale_hint(data, y_axes);
    let chart_data = if log_hint.use_log {
        map_to_log_scale(data, y_axes, log_hint.domain_min)
    } else {
        data.to_vec()
    };
    let row_count = chart_data.len();
    let x_key = config.x_axis.clone().unwrap_or_else(|| "__index".into());

    // The Y domain spans every series (hidden included — recharts does not
    // rescale when a series is hidden; the bar slots keep theirs too).
    let mut values: Vec<f64> = Vec::new();
    for key in y_axes {
        for point in &chart_data {
            if let Some(v) = to_number(point.get(key).unwrap_or(&ChartValue::Null)) {
                if v.is_finite() {
                    values.push(v);
                }
            }
        }
    }
    let y_domain = lean_y_domain(&values);
    let span = y_domain[1] - y_domain[0];

    // The zero baseline recharts hangs every bar from. A domain that does not
    // contain zero (the flat arms) clamps to the nearest edge — recharts
    // draws to the true zero line and lets the plot clip it.
    let zero_y = (1.0 - (0.0 - y_domain[0]) / span).clamp(0.0, 1.0) as f32;

    let k = kit(dark);
    let palette = series_palette(k);
    let series_count = y_axes.len();
    let band = if row_count > 0 {
        1.0 / row_count as f32
    } else {
        0.0
    };
    // recharts' barCategoryGap '10%': the category's content is the centred
    // 90% of its band; the series split it into equal slots.
    let content = band * (1.0 - BAR_CATEGORY_GAP);
    let slot = if series_count > 0 {
        content / series_count as f32
    } else {
        0.0
    };

    let series: Vec<BarSeriesPlan> = y_axes
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let mut rects = Vec::with_capacity(row_count);
            let mut labels = Vec::with_capacity(row_count);
            for (r, point) in chart_data.iter().enumerate() {
                let slot_value = point.get(key).unwrap_or(&ChartValue::Null);
                let v = to_number(slot_value).filter(|v| v.is_finite());
                match v {
                    None => {
                        rects.push(None); // recharts paints no bar for null/NaN
                        labels.push(None);
                    }
                    Some(v) => {
                        // The series slot inside its row's band content.
                        let x = r as f32 * band + band * BAR_CATEGORY_GAP * 0.5 + i as f32 * slot;
                        // The value's top edge and the baseline it hangs from.
                        let y_v = (1.0 - (v - y_domain[0]) / span) as f32;
                        let y = y_v.min(zero_y);
                        let h = (y_v - zero_y).abs();
                        rects.push(Some([x, y, slot, h]));
                        labels.push((config.show_values).then(|| {
                            // React 93-101: `formatter={logHint.use
                            // ? (v) => logTickFormatter(Number(v)) :
                            // undefined}` — `logTickFormatter` is
                            // `formatCompact(10^v)` over the mapped value;
                            // `undefined` leaves recharts' default `String`
                            // display of the slot.
                            if log_hint.use_log {
                                (seams.format_compact)(10.0_f64.powf(v))
                            } else {
                                match slot_value {
                                    ChartValue::Text(s) => s.clone(),
                                    ChartValue::Number(n) => js_string(*n),
                                    ChartValue::Null => String::new(),
                                }
                            }
                        }));
                    }
                }
            }
            BarSeriesPlan {
                key: key.clone(),
                color: palette[i % palette.len()],
                hidden: hidden.contains(key),
                rects,
                labels,
            }
        })
        .collect();

    let (y_ticks, grid_ys) = y_tick_plan(y_domain, log_hint.use_log, seams);
    // Bars always use categorical bands, even when the config carries time ticks.
    let (x_ticks, grid_xs) = category_ticks(&chart_data, &x_key, seams);

    BarChartPlan {
        chart_data,
        log_hint,
        x_key,
        multi_series,
        series,
        y_domain,
        y_ticks,
        x_ticks,
        row_count,
        grid_xs,
        grid_ys,
    }
}

// ---- The shapes ---------------------------------------------------------------

/// One series' bars: a rectangle fill per drawable row, in the series colour
/// (React's `<Bar fill>` — recharts' Bar has no stroke by default). The 3pt
/// rounded top corners are the documented cosmetic trade; a zero-height rect
/// (a zero value) paints nothing.
fn series_shape(series: &BarSeriesPlan) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for rect in series.rects.iter().flatten() {
        let [x, y, w, h] = *rect;
        if w > 0.0 && h > 0.0 {
            shape = shape.fill(
                vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
                series.color,
            );
        }
    }
    shape
}

// ---- The engine ---------------------------------------------------------------

/// The bar chart engine. Cloning shares [`EngineState`] (and the seams), so a
/// factory that clones one engine per build keeps the user's toggles and
/// hover across frames — the component's retained state.
#[derive(Clone)]
pub struct BarChartRenderer {
    pub(super) palette: Option<super::NamedPalette>,
    state: Rc<RefCell<EngineState>>,
    seams: FormatSeams,
}

impl BarChartRenderer {
    pub fn new() -> Self {
        Self {
            palette: None,
            state: Rc::new(RefCell::new(EngineState::default())),
            seams: FormatSeams::default(),
        }
    }

    /// Wire the T079 `formatCompact` port (or a test probe) — the Y tick
    /// formatter, the `logTickFormatter` arms and the tooltip values.
    pub fn format_compact(mut self, f: Rc<dyn Fn(f64) -> String>) -> Self {
        self.seams.format_compact = f;
        self
    }

    /// Wire the T079 `formatAxisTick` port (or a test probe) — the
    /// categorical X tick formatter. (`formatEpochMs` stays in the shared
    /// `FormatSeams` but is never wired here: the Bar source's XAxis has no
    /// time-domain arm and never imports it.)
    pub fn format_axis_tick(mut self, f: Rc<dyn Fn(&ChartValue) -> String>) -> Self {
        self.seams.format_axis_tick = f;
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

impl Default for BarChartRenderer {
    fn default() -> Self {
        Self::new()
    }
}

/// The canvas's renderer-factory injection point: `ChartType::Bar` gets this
/// engine (cloned per build, sharing its state), every other type keeps the
/// honest placeholder. This is the wiring the chart-view track passes to
/// `ChartCanvas::renderer_factory`.
pub fn renderer_factory<S: 'static>(
    engine: BarChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Bar => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

impl<S: 'static> ChartRenderer<S> for BarChartRenderer {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        let k = kit(ctx.dark);
        let (hidden, hovered) = {
            let state = self.state.borrow();
            (state.hidden.clone(), state.hovered)
        };
        let mut plan = bar_chart_plan(ctx.data, ctx.config, &hidden, ctx.dark, &self.seams);
        if let Some(palette) = &self.palette {
            for (slot, series) in plan.series.iter_mut().enumerate() {
                series.color = palette.at(slot);
            }
        }
        let hovered = hovered.filter(|i| *i < plan.row_count);
        build_el(ctx, &plan, hovered, &self.seams, k, &self.state)
    }
}

/// The `LabelList` overlay: one band column per data row, whose children are
/// the series slots (the same 90%/m shares the bars split, centred the same
/// way), each holding its bar's value label at the top of the band — the
/// `position="top"` labels in the exact horizontal slot their bar occupies.
/// Hidden series and value-less rows keep an empty slot so the visible labels
/// stay aligned with their bars (the slots are fractions of the parent, but
/// the group is what centres).
fn values_overlay(plan: &BarChartPlan, k: &Kit) -> El {
    let mut overlay = row().key(VALUES_KEY).absolute(0.0, 0.0).w_full().h_full();
    if plan.row_count == 0 || plan.series.is_empty() {
        return overlay;
    }
    let band = 1.0 / plan.row_count as f32;
    // The label slot = the bar slot: the category content's share per series.
    let slot = (1.0 - BAR_CATEGORY_GAP) / plan.series.len() as f32;
    for r in 0..plan.row_count {
        let mut band_row = row()
            .key(format!("{VALUES_BAND_PREFIX}{r}"))
            .w_frac(band)
            .h_full()
            .justify_center(); // the slot group centres, as the bars' content does
        for series in &plan.series {
            let label = if series.hidden {
                None
            } else {
                series.labels.get(r).cloned().flatten()
            };
            let slot_el = match label {
                Some(t) => text(t)
                    .key(format!("{VALUE_PREFIX}{r}-{}", series.key))
                    .w_frac(slot)
                    .font(k.ty.small) // LabelList fontSize: 11
                    .color(k.c.text_muted) // fill: var(--c-fg-secondary)
                    .align(Align::Center) // centred over the bar's slot
                    .wrap(),
                None => el().w_frac(slot), // the empty slot keeps the geometry
            };
            band_row = band_row.child(slot_el);
        }
        overlay = overlay.child(band_row);
    }
    overlay
}

/// The tree: recharts' `<BarChart>` composition as the flexbox frame the
/// module docs describe.
fn build_el<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    plan: &BarChartPlan,
    hovered: Option<usize>,
    seams: &FormatSeams,
    k: &Kit,
    state: &Rc<RefCell<EngineState>>,
) -> El {
    let frame = Frame {
        keys: &FRAME_KEYS,
        chart_data: &plan.chart_data,
        use_log: plan.log_hint.use_log,
        multi_series: plan.multi_series,
        x_ticks: &plan.x_ticks,
        y_ticks: &plan.y_ticks,
        grid_xs: &plan.grid_xs,
        grid_ys: &plan.grid_ys,
        hovered,
        seams,
    };
    let mut plot = frame.plot(k, ctx.config.show_grid);
    for series in plan.series.iter().filter(|s| !s.hidden) {
        plot = plot.child(
            canvas(series_shape(series))
                .key(format!("{SERIES_KEY_PREFIX}{}", series.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full(),
        );
    }
    // The LabelList, under the hit layer: labels never block the pointer.
    if ctx.config.show_values {
        plot = plot.child(values_overlay(plan, k));
    }

    let series = plan.series.iter().map(|s| Series {
        key: &s.key,
        color: s.color,
        hidden: s.hidden,
    });
    frame.finish(ctx, k, state, series, plot)
}
