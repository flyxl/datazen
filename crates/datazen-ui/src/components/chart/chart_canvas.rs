
use crate::ui::prelude::*;
use std::collections::BTreeMap;
use std::rc::Rc;

pub const CANVAS_KEY: &str = "chart-canvas";
pub const CANVAS_CONTAINER_KEY: &str = "chart-canvas-container";

pub const PAD_FULL: f32 = 16.0;
pub const PAD_COMPACT: f32 = 4.0;


pub use datazen_ui_api::{
    AggregationType, ChartConfig, ChartSortBy as ChartSort, ChartType, InferredFieldType,
};

pub const ALL_CHART_TYPES: [ChartType; 5] = ChartType::ALL;

fn chart_label(kind: ChartType) -> &'static str {
    match kind {
        ChartType::Bar => "Bar",
        ChartType::Line => "Line",
        ChartType::Pie => "Pie",
        ChartType::Scatter => "Scatter",
        ChartType::Area => "Area",
    }
}

pub fn renderer_note_key(chart_type: ChartType) -> &'static str {
    match chart_type {
        ChartType::Bar => "chart-renderer-note-bar",
        ChartType::Line => "chart-renderer-note-line",
        ChartType::Pie => "chart-renderer-note-pie",
        ChartType::Scatter => "chart-renderer-note-scatter",
        ChartType::Area => "chart-renderer-note-area",
    }
}

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub struct ChartField {
    pub name: String,
    pub data_type: String,
    pub inferred_type: InferredFieldType,
    pub distinct_count: Option<u64>,
    pub sample_values: Vec<ChartValue>,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub enum ChartValue {
    Text(String),
    Number(f64),
    Null,
}

#[allow(dead_code)]
impl ChartValue {
    pub fn as_display(&self) -> String {
        match self {
            Self::Text(s) => s.clone(),
            Self::Number(n) => n.to_string(),
            Self::Null => String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[allow(dead_code)]
pub struct ChartDataPoint {
    values: BTreeMap<String, ChartValue>,
}

#[allow(dead_code)]
impl ChartDataPoint {
    pub fn new() -> Self {
        Self {
            values: BTreeMap::new(),
        }
    }

    pub fn with(mut self, key: impl Into<String>, value: ChartValue) -> Self {
        self.values.insert(key.into(), value);
        self
    }

    pub fn insert(&mut self, key: impl Into<String>, value: ChartValue) {
        self.values.insert(key.into(), value);
    }

    pub fn get(&self, key: &str) -> Option<&ChartValue> {
        self.values.get(key)
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}


#[allow(dead_code)]
pub struct ChartRenderContext<'a, S: 'static> {
    pub data: &'a [ChartDataPoint],
    pub config: &'a ChartConfig,
    pub compact: bool,
    pub dark: bool,
    pub on_data_point_click: Option<Rc<dyn Fn(&mut S, usize) + 'static>>,
}

#[allow(dead_code)]
pub trait ChartRenderer<S: 'static> {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El;
}

pub type RendererFactory<S> = dyn Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> + 'static;

#[allow(dead_code)]
pub struct PlaceholderChartRenderer {
    chart_type: ChartType,
}

#[allow(dead_code)]
impl PlaceholderChartRenderer {
    pub fn new(chart_type: ChartType) -> Self {
        Self { chart_type }
    }
}

impl<S: 'static> ChartRenderer<S> for PlaceholderChartRenderer {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        let k = kit(ctx.dark);
        let note_key = renderer_note_key(self.chart_type);
        layout::full_column(note_key)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .center()
            .child(
                crate::ui::typography::secondary(
                    k,
                    format!("{} renderer not ported", chart_label(self.chart_type)),
                )
                .key(format!("{note_key}-text"))
                .wrap(),
            )
    }
}

pub fn placeholder_renderer<S: 'static>(chart_type: ChartType) -> Box<dyn ChartRenderer<S>> {
    Box::new(PlaceholderChartRenderer::new(chart_type))
}


#[allow(dead_code)]
pub struct ChartCanvas<'a, S: 'static> {
    config: &'a ChartConfig,
    data: &'a [ChartDataPoint],
    dark: bool,
    compact: bool,
    height: Option<f32>,
    on_data_point_click: Option<Rc<dyn Fn(&mut S, usize) + 'static>>,
    on_measured: Option<Rc<dyn Fn(&mut S, [f32; 4]) + 'static>>,
    factory: Option<Box<RendererFactory<S>>>,
}

#[allow(dead_code)]
impl<'a, S: 'static> ChartCanvas<'a, S> {
    pub fn new(config: &'a ChartConfig, data: &'a [ChartDataPoint]) -> Self {
        Self {
            config,
            data,
            dark: true,
            compact: false,
            height: None,
            on_data_point_click: None,
            on_measured: None,
            factory: None,
        }
    }

    crate::ui::setters! {
        pub dark: bool;
        pub compact: bool;
        pub height: f32 => Some;
    }

    crate::ui::callbacks! {
        on_data_point_click(&mut S, usize);
        on_measured(&mut S, [f32; 4]);
    }

    pub fn renderer_factory(
        mut self,
        f: impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> + 'static,
    ) -> Self {
        self.factory = Some(Box::new(f));
        self
    }

    pub fn build(self) -> El {
        let mut viewport = layout::flexible_column(CANVAS_CONTAINER_KEY).min_h(0.0);
        viewport = match self.height {
            Some(h) => viewport.h(h),
            None => viewport.grow(1.0),
        };
        if let Some(on_measured) = self.on_measured {
            viewport = viewport
                .on_layout_tx(move |s: &mut S, r: [f32; 4], _tx: &mut Tx| on_measured(s, r));
        }

        let default_factory: &RendererFactory<S> = &placeholder_renderer::<S>;
        let factory = self.factory.as_deref().unwrap_or(default_factory);
        let renderer = factory(self.config.chart_type);
        let ctx = ChartRenderContext {
            data: self.data,
            config: self.config,
            compact: self.compact,
            dark: self.dark,
            on_data_point_click: self.on_data_point_click,
        };
        let renderer_el = renderer.render(&ctx);

        let pad = if self.compact { PAD_COMPACT } else { PAD_FULL };
        layout::full_column(CANVAS_KEY)
            .h_full()
            .min_w(0.0)
            .padding(pad)
            .child(viewport.child(renderer_el))
    }
}

#[cfg(test)]
mod data_point_tests;
