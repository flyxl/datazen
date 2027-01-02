
use crate::ui::layout::Flexible;
use rune::{el, row, text, Align, El, Shape};
use std::collections::BTreeSet;

use super::super::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartRenderer, ChartType, ChartValue, PlaceholderChartRenderer,
};

use super::cartesian::{frame_keys, FrameKeys, Series};
use super::plot::{ChartPlan, PlanFn, PlotSeries, Renderer, XAxis};
pub use super::series::FormatSeams;
use super::series::{lean_y_domain, value_label, SeriesData};
use super::series::{series_palette, to_number};
use crate::ui::kit::kit;
use rune_kit::Kit;

frame_keys!("bar-chart");
pub const VALUES_KEY: &str = "bar-chart-values";
pub const VALUES_BAND_PREFIX: &str = "bar-chart-values-band-";
pub const VALUE_PREFIX: &str = "bar-chart-value-";

const BAR_CATEGORY_GAP: f32 = 0.10;

#[derive(Clone, Debug)]
pub struct BarSeriesPlan {
    pub key: String,
    pub color: rune::Color,
    pub hidden: bool,
    pub rects: Vec<Option<[f32; 4]>>,
    pub labels: Vec<Option<String>>,
}

pub type BarChartPlan = ChartPlan<BarSeriesPlan>;

pub fn bar_chart_plan(
    data: &[ChartDataPoint],
    config: &ChartConfig,
    hidden: &BTreeSet<String>,
    dark: bool,
    seams: &FormatSeams,
) -> BarChartPlan {
    let data = SeriesData::new(data, config);
    let y_axes = &config.y_axes;
    let row_count = data.chart_data.len();
    let y_domain = lean_y_domain(&data.values);
    let span = y_domain[1] - y_domain[0];

    let zero_y = (1.0 - (0.0 - y_domain[0]) / span).clamp(0.0, 1.0) as f32;

    let k = kit(dark);
    let palette = series_palette(k);
    let series_count = y_axes.len();
    let band = if row_count > 0 {
        1.0 / row_count as f32
    } else {
        0.0
    };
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
            for (r, point) in data.chart_data.iter().enumerate() {
                let slot_value = point.get(key).unwrap_or(&ChartValue::Null);
                let v = to_number(slot_value).filter(|v| v.is_finite());
                match v {
                    None => {
                        rects.push(None);
                        labels.push(None);
                    }
                    Some(v) => {
                        let x = r as f32 * band + band * BAR_CATEGORY_GAP * 0.5 + i as f32 * slot;
                        let y_v = (1.0 - (v - y_domain[0]) / span) as f32;
                        let y = y_v.min(zero_y);
                        let h = (y_v - zero_y).abs();
                        rects.push(Some([x, y, slot, h]));
                        labels.push(
                            config
                                .show_values
                                .then(|| value_label(slot_value, data.log_hint.use_log, seams)),
                        );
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

    ChartPlan::new(data, series, y_domain, config, seams, XAxis::Bands)
}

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

pub type BarChartRenderer = Renderer<BarSeriesPlan>;

pub fn renderer_factory<S: 'static>(
    engine: BarChartRenderer,
) -> impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> {
    move |chart_type| match chart_type {
        ChartType::Bar => Box::new(engine.clone()),
        other => Box::new(PlaceholderChartRenderer::new(other)),
    }
}

fn values_overlay(plan: &BarChartPlan, k: &Kit) -> El {
    let mut overlay = row().key(VALUES_KEY).cover_parent();
    if plan.row_count == 0 || plan.series.is_empty() {
        return overlay;
    }
    let band = 1.0 / plan.row_count as f32;
    let slot = (1.0 - BAR_CATEGORY_GAP) / plan.series.len() as f32;
    for r in 0..plan.row_count {
        let mut band_row = row()
            .key(format!("{VALUES_BAND_PREFIX}{r}"))
            .w_frac(band)
            .h_full()
            .justify_center();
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
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .align(Align::Center)
                    .wrap(),
                None => el().w_frac(slot),
            };
            band_row = band_row.child(slot_el);
        }
        overlay = overlay.child(band_row);
    }
    overlay
}

impl PlotSeries for BarSeriesPlan {
    const KEYS: FrameKeys = FRAME_KEYS;
    const PLAN: PlanFn<Self> = bar_chart_plan;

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
        series_shape(self)
    }

    fn overlays(
        mut plot: El,
        plan: &BarChartPlan,
        config: &ChartConfig,
        _hovered: Option<usize>,
        k: &Kit,
    ) -> El {
        if config.show_values {
            plot = plot.child(values_overlay(plan, k));
        }
        plot
    }
}
