
use crate::ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use rune::{canvas, el, Shape};

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderContext, ChartRenderer, ChartType, ChartValue,
    PlaceholderChartRenderer,
};
use super::series::{js_string, series_palette, to_number};


pub const ROOT_KEY: &str = "pie-chart";
pub const PIE_KEY: &str = "pie-chart-pie";
pub const LABELS_KEY: &str = "pie-chart-labels";
pub const LABEL_PREFIX: &str = "pie-chart-label-";
pub const HIT_ZONE_KEY: &str = "pie-chart-hit-zone";
pub const HIT_CELL_PREFIX: &str = "pie-chart-hit-";
pub const LEGEND_KEY: &str = "pie-chart-legend";
pub const LEGEND_ITEM_PREFIX: &str = "pie-chart-legend-item-";
pub const LEGEND_SWATCH_PREFIX: &str = "pie-chart-legend-swatch-";
pub const LEGEND_NAME_PREFIX: &str = "pie-chart-legend-name-";
pub const TOOLTIP_KEY: &str = "pie-chart-tooltip";

const CENTER: f32 = 0.5;
const OUTER_RADIUS: f32 = 0.35;
const LEGEND_H: f32 = 22.0;
const LEGEND_GAP: f32 = 8.0;
const LEGEND_ENTRY_GAP: f32 = 4.0;
const SWATCH: f32 = 8.0;
const LABEL_H: f32 = 18.0;
const LABEL_GAP: f32 = 8.0;
const TOOLTIP_DX: f32 = 2.0;
const TOOLTIP_DY: f32 = 8.0;
pub const HIT_GRID: usize = 16;
const ARC_RESOLUTION: usize = 64;


#[derive(Clone, Debug)]
pub struct PieSlicePlan {
    pub row: usize,
    pub name: String,
    pub value: Option<f64>,
    pub color: rune::Color,
    pub start: f64,
    pub weight: f64,
    pub label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PieChartPlan {
    pub y_key: Option<String>,
    pub name_key: String,
    pub total: f64,
    pub slices: Vec<PieSlicePlan>,
    pub row_count: usize,
}

fn round0(v: f64) -> String {
    format!("{:.0}", v)
}

pub fn pie_chart_plan(data: &[ChartDataPoint], config: &ChartConfig, dark: bool) -> PieChartPlan {
    let y_key = config.y_axes.first().cloned();
    let name_key = config.x_axis.clone().unwrap_or_else(|| "__index".into());

    let mut total = 0.0;
    let mut values: Vec<Option<f64>> = Vec::with_capacity(data.len());
    for point in data {
        let v = y_key
            .as_deref()
            .and_then(|key| to_number(point.get(key).unwrap_or(&ChartValue::Null)))
            .filter(|v| v.is_finite());
        if let Some(v) = v {
            total += v;
        }
        values.push(v);
    }

    let k = kit(dark);
    let palette = series_palette(k);
    let mut start = 0.0;
    let mut slices = Vec::with_capacity(data.len());
    for (row, point) in data.iter().enumerate() {
        let v = values[row];
        let weight = match (v, total.partial_cmp(&0.0)) {
            (Some(v), Some(order)) if order.is_gt() && v > 0.0 => v / total * std::f64::consts::TAU,
            _ => 0.0,
        };
        let name = match point.get(&name_key) {
            Some(ChartValue::Text(s)) => s.clone(),
            Some(ChartValue::Number(n)) => js_string(*n),
            _ => String::new(),
        };
        let label = match (config.show_values, v, total.partial_cmp(&0.0)) {
            (true, Some(v), Some(order)) if order.is_gt() && v > 0.0 => {
                Some(format!("{}: {}%", name, round0(v / total * 100.0)))
            }
            (true, _, _) => Some(format!("{}: 0%", name)),
            (false, _, _) => None,
        };
        slices.push(PieSlicePlan {
            row,
            name,
            value: v,
            color: palette[row % palette.len()],
            start,
            weight,
            label,
        });
        start += weight;
    }

    PieChartPlan {
        y_key,
        name_key,
        total,
        slices,
        row_count: data.len(),
    }
}


pub fn wedge_polygon(start: f64, weight: f64) -> Vec<[f32; 2]> {
    let segments = (weight / std::f64::consts::TAU * ARC_RESOLUTION as f64).ceil() as usize;
    let segments = segments.max(2);
    let mut polygon = vec![[CENTER, CENTER]];
    for i in 0..=segments {
        let angle = start + weight * i as f64 / segments as f64;
        let theta = angle - std::f64::consts::FRAC_PI_2;
        polygon.push([
            CENTER + OUTER_RADIUS * theta.cos() as f32,
            CENTER + OUTER_RADIUS * theta.sin() as f32,
        ]);
    }
    polygon
}

fn pie_shape(plan: &PieChartPlan) -> Shape {
    let mut shape = Shape::new().view_box(1.0, 1.0);
    for slice in &plan.slices {
        if slice.weight > 0.0 {
            shape = shape.fill(wedge_polygon(slice.start, slice.weight), slice.color);
        }
    }
    shape
}


fn tooltip_line(slice: &PieSlicePlan) -> String {
    let value = match slice.value {
        Some(v) => js_string(v),
        None => String::new(),
    };
    if slice.name.is_empty() {
        value
    } else {
        format!("{} : {}", slice.name, value)
    }
}

fn plain_tooltip_box(slice: &PieSlicePlan, k: &Kit) -> El {
    col()
        .key(TOOLTIP_KEY)
        .framed(k, k.radius.md, k.c.layer_01)
        .child(
            styled_text(tooltip_line(slice), k.ty.text_xsmall, k.c.text_strong)
                .key(format!("{TOOLTIP_KEY}-item-0")),
        )
}

fn tooltip_el(slice: &PieSlicePlan, k: &Kit) -> El {
    plain_tooltip_box(slice, k).absolute(TOOLTIP_DX, TOOLTIP_DY)
}


pub fn slice_at(plan: &PieChartPlan, x: f32, y: f32) -> Option<usize> {
    let dx = x as f64 - CENTER as f64;
    let dy = y as f64 - CENTER as f64;
    if (dx * dx + dy * dy).sqrt() > OUTER_RADIUS as f64 {
        return None;
    }
    let angle = (dy.atan2(dx) + std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU)
        % std::f64::consts::TAU;
    let mut cursor = 0.0;
    for slice in &plan.slices {
        cursor += slice.weight;
        if angle < cursor {
            return Some(slice.row);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn hit_cell<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    plan: &PieChartPlan,
    r: usize,
    c: usize,
    hovered_cell: Option<(usize, usize)>,
    k: &Kit,
    state: &Rc<RefCell<EngineState>>,
) -> El {
    let centre = [
        (c as f32 + 0.5) / HIT_GRID as f32,
        (r as f32 + 0.5) / HIT_GRID as f32,
    ];
    let owner = slice_at(plan, centre[0], centre[1]);
    let mut cell = el().key(format!("{HIT_CELL_PREFIX}{r}-{c}")).a11y_hidden();
    let hover_state = Rc::clone(state);
    cell = cell.on_hover(move |_s: &mut S| {
        let mut st = hover_state.borrow_mut();
        st.hovered = owner;
        st.hovered_cell = owner.map(|_| (r, c));
    });
    if let (Some(on_click), Some(row)) = (ctx.on_data_point_click.as_ref(), owner) {
        let on_click = Rc::clone(on_click);
        cell = cell.on_press(move |s: &mut S| on_click(s, row));
    }
    if let (Some(slice), Some((hr, hc))) = (
        owner.and_then(|row| plan.slices.iter().find(|slice| slice.row == row)),
        hovered_cell,
    ) {
        cell.push_if((r, c) == (hr, hc), || tooltip_el(slice, k));
    }
    cell
}


#[derive(Default)]
struct EngineState {
    hovered: Option<usize>,
    hovered_cell: Option<(usize, usize)>,
}

#[derive(Clone)]
pub struct PieChartRenderer {
    pub(super) palette: Option<super::NamedPalette>,
    state: Rc<RefCell<EngineState>>,
}

impl PieChartRenderer {
    pub fn new() -> Self {
        Self {
            palette: None,
            state: Rc::new(RefCell::new(EngineState::default())),
        }
    }

    pub fn hovered_slice(&self) -> Option<usize> {
        self.state.borrow().hovered
    }

    pub fn hovered_cell(&self) -> Option<(usize, usize)> {
        self.state.borrow().hovered_cell
    }
}

impl Default for PieChartRenderer {
    fn default() -> Self {
        Self::new()
    }
}

pub fn renderer_factory<S: 'static>(
    engine: PieChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Pie => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

impl<S: 'static> ChartRenderer<S> for PieChartRenderer {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        let k = kit(ctx.dark);
        let (hovered, hovered_cell) = {
            let state = self.state.borrow();
            (state.hovered, state.hovered_cell)
        };
        let mut plan = pie_chart_plan(ctx.data, ctx.config, ctx.dark);
        if let Some(palette) = &self.palette {
            for slice in &mut plan.slices {
                slice.color = palette.at(slice.row);
            }
        }
        let hovered = hovered.filter(|row| plan.slices.iter().any(|s| s.row == *row));
        let hovered_cell = hovered_cell.filter(|_| hovered.is_some());
        build_el(ctx, &plan, hovered_cell, k, &self.state)
    }
}

fn labels_row(plan: &PieChartPlan, k: &Kit) -> El {
    let mut labels = row()
        .key(LABELS_KEY)
        .h(LABEL_H)
        .w_full()
        .flex_wrap()
        .center()
        .gap(LABEL_GAP);
    for slice in plan.slices.iter().filter(|s| s.label.is_some()) {
        let label = slice.label.clone().unwrap_or_default();
        labels = labels.child(
            text(label)
                .key(format!("{LABEL_PREFIX}{}", slice.row))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    labels
}

fn legend_row(plan: &PieChartPlan, k: &Kit) -> El {
    let mut bar = row()
        .key(LEGEND_KEY)
        .h(LEGEND_H)
        .w_full()
        .flex_wrap()
        .center()
        .gap(LEGEND_GAP);
    for slice in &plan.slices {
        let item = row()
            .key(format!("{LEGEND_ITEM_PREFIX}{}", slice.row))
            .center()
            .gap(LEGEND_ENTRY_GAP)
            .child(
                el().key(format!("{LEGEND_SWATCH_PREFIX}{}", slice.row))
                    .w(SWATCH)
                    .h(SWATCH)
                    .radius(k.radius.sm)
                    .fill(slice.color),
            )
            .child(
                text(slice.name.clone())
                    .key(format!("{LEGEND_NAME_PREFIX}{}", slice.row))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_strong)
                    .wrap(),
            );
        bar = bar.child(item);
    }
    bar
}

fn build_el<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    plan: &PieChartPlan,
    hovered_cell: Option<(usize, usize)>,
    k: &Kit,
    state: &Rc<RefCell<EngineState>>,
) -> El {
    let mut plot = el()
        .key("pie-chart-plot")
        .aspect_fit(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(canvas(pie_shape(plan)).key(PIE_KEY).cover_parent());
    let clear_state = Rc::clone(state);
    let mut zone = col().key(HIT_ZONE_KEY).cover_parent().on_hover_change(
        move |_s: &mut S, inside: bool, tx: &mut Tx| {
            if !inside {
                let mut st = clear_state.borrow_mut();
                st.hovered = None;
                st.hovered_cell = None;
                tx.instant();
            }
        },
    );
    for r in 0..HIT_GRID {
        let mut grid_row = row().key(format!("pie-chart-hit-row-{r}")).flex_height();
        for c in 0..HIT_GRID {
            grid_row = grid_row.child(
                hit_cell(ctx, plan, r, c, hovered_cell, k, state)
                    .w_frac(1.0 / HIT_GRID as f32)
                    .h_full(),
            );
        }
        zone = zone.child(grid_row);
    }
    plot = plot.child(zone);

    let mut root = crate::ui::layout::full_column(ROOT_KEY)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .items_center()
        .child(plot);

    root.push_if(ctx.config.show_values, || labels_row(plan, k));

    root.push_if(ctx.config.show_legend, || legend_row(plan, k));
    root
}
