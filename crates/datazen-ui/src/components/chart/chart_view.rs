
use crate::ui::prelude::*;
use std::borrow::Cow;
use std::rc::Rc;

use rune::{el, ScrollSpec};

use super::chart_canvas::{
    ChartCanvas, ChartConfig, ChartDataPoint, ChartField, ChartRenderer, ChartType,
    InferredFieldType, RendererFactory,
};
use super::chart_empty_state::{ChartEmptyReason, ChartEmptyState};
use super::chart_toolbar::{ChartToolbar, ExportFormat};
use crate::icons::ICON_MINIMIZE_2;

pub const ROOT_KEY: &str = "chart-view";
pub const BODY_KEY: &str = "chart-view-body";
pub const AXIS_SLOT_KEY: &str = "chart-view-axis-slot";
pub const AXIS_SLOT_NOTE_KEY: &str = "chart-view-axis-slot-note";
pub const AREA_KEY: &str = "chart-view-area";
pub const SPLIT_GRID_KEY: &str = "chart-view-split-grid";
pub const OVERLAY_KEY: &str = "chart-view-expand";
pub const OVERLAY_BAR_KEY: &str = "chart-view-expand-bar";
pub const OVERLAY_TITLE_KEY: &str = "chart-view-expand-title";
pub const OVERLAY_SPACER_KEY: &str = "chart-view-expand-spacer";
pub const OVERLAY_PNG_KEY: &str = "chart-view-expand-png";
pub const OVERLAY_SVG_KEY: &str = "chart-view-expand-svg";
pub const OVERLAY_SEP_KEY: &str = "chart-view-expand-sep";
pub const OVERLAY_CLOSE_KEY: &str = "chart-view-expand-close";
pub const OVERLAY_CONTENT_KEY: &str = "chart-view-expand-content";
pub const OVERLAY_AREA_KEY: &str = "chart-view-expand-area";

const OVERLAY_TOP: f32 = 40.0;
const OVERLAY_BG_ALPHA: f32 = 0.95;
const BAR_GAP: f32 = 8.0;
const BAR_PAD_X: f32 = 16.0;
const BAR_PAD_Y: f32 = 8.0;
const SEP_MX: f32 = 4.0;
const SEP_H: f32 = 16.0;
const SEP_W: f32 = 1.0;
const BUTTON_PAD_X: f32 = 8.0;
const BUTTON_PAD_Y: f32 = 4.0;
const ICON_SIZE: f32 = 14.0;
const SPLIT_GAP: f32 = 8.0;
const SPLIT_PAD: f32 = 8.0;
const SPLIT_COLUMNS: usize = 2;
const TILE_H: f32 = 224.0;
const TILE_MIN_H_BASE: f32 = 200.0;
const CHIP_X: f32 = 8.0;
const CHIP_Y: f32 = 4.0;
const AXIS_SLOT_W: f32 = 208.0;

pub const MAX_CHART_ROWS: usize = 1000;

type ChangeFn<S> = Rc<dyn Fn(&mut S, ChartConfig)>;
type ExportFn<S> = Rc<dyn Fn(&mut S, &mut rune::Tx, ExportFormat)>;
type DataPointClickFn<S> = Rc<dyn Fn(&mut S, usize)>;


#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatementResult {
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<StatementCell>>,
}

pub use crate::support::chart_field_inference::ChartColumn as ColumnInfo;

#[derive(Clone, Debug, PartialEq)]
pub enum StatementCell {
    Text(String),
    Number(f64),
    Bool(bool),
    Null,
    NonScalar,
}

pub use datazen_ui_api::ChartRecommendation;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransformResult {
    pub data: Vec<ChartDataPoint>,
    pub series_keys: Vec<String>,
}


pub trait ChartPipeline {
    fn infer_fields(&self, result: &StatementResult) -> Vec<ChartField>;
    fn recommend(&self, fields: &[ChartField], row_count: usize) -> Option<ChartRecommendation>;
    fn transform(&self, result: &StatementResult, config: &ChartConfig) -> TransformResult;
}


#[derive(Clone, Debug)]
pub struct ConfigSync {
    pub config: ChartConfig,
    pub notify: Option<ChartConfig>,
}

pub fn sync_config(
    saved: Option<&ChartConfig>,
    recommendation: Option<&ChartRecommendation>,
    fields: &[ChartField],
) -> ConfigSync {
    match saved {
        Some(saved) => ConfigSync {
            config: saved.clone(),
            notify: None,
        },
        None => {
            let derived = match recommendation {
                Some(rec) => recommendation_to_config(rec),
                None => default_config(fields),
            };
            ConfigSync {
                notify: Some(derived.clone()),
                config: derived,
            }
        }
    }
}

pub fn recommendation_to_config(rec: &ChartRecommendation) -> ChartConfig {
    ChartConfig {
        chart_type: rec.chart_type,
        x_axis: rec.x_axis.clone(),
        y_axes: rec.y_axes.clone(),
        group_by: rec.group_by.clone(),
        aggregation: rec.aggregation,
        ..ChartConfig::default()
    }
}

pub fn default_config(fields: &[ChartField]) -> ChartConfig {
    let numerics: Vec<&ChartField> = fields
        .iter()
        .filter(|f| f.inferred_type == InferredFieldType::Numeric)
        .collect();
    ChartConfig {
        y_axes: numerics
            .first()
            .map(|f| f.name.clone())
            .into_iter()
            .collect(),
        ..ChartConfig::default()
    }
}

fn truncate(result: &StatementResult) -> Cow<'_, StatementResult> {
    if result.rows.len() > MAX_CHART_ROWS {
        Cow::Owned(StatementResult {
            columns: result.columns.clone(),
            rows: result.rows[..MAX_CHART_ROWS].to_vec(),
        })
    } else {
        Cow::Borrowed(result)
    }
}

pub(crate) fn render_config(config: &ChartConfig, series_keys: &[String]) -> ChartConfig {
    match config.group_by.as_deref() {
        None => config.clone(),
        Some(_) => ChartConfig {
            y_axes: series_keys.to_vec(),
            group_by: None,
            ..config.clone()
        },
    }
}


pub struct AxisSlot<'a, S: 'static> {
    pub fields: &'a [ChartField],
    pub config: &'a ChartConfig,
    pub recommendation: Option<&'a ChartRecommendation>,
    pub on_change: Option<ChangeFn<S>>,
}

pub type AxisSlotFn<S> = Rc<dyn for<'a> Fn(&'a AxisSlot<'a, S>) -> El>;


pub struct ChartView<'a, S: 'static> {
    result: &'a StatementResult,
    pipeline: &'a dyn ChartPipeline,
    config: &'a ChartConfig,
    expanded: bool,
    modal_expansion: bool,
    split_view: bool,
    palette_epoch: u32,
    export_open: bool,
    show_export: bool,
    wrap_toolbar: bool,
    overlay_status: Option<(&'static str, String)>,
    on_export: Option<ExportFn<S>>,
    on_data_point_click: Option<DataPointClickFn<S>>,
    axis_slot: Option<AxisSlotFn<S>>,
    renderer_factory: Option<Rc<RendererFactory<S>>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for ChartView<'_, S> {
        on_change(&mut S, ChartConfig);
        on_toggle_split(&mut S);
        on_expand(&mut S);
        on_close(&mut S);
        on_export_toggle(&mut S);
        on_export_close(&mut S);
    }
}

impl<'a, S: 'static> ChartView<'a, S> {
    pub fn new(
        result: &'a StatementResult,
        pipeline: &'a dyn ChartPipeline,
        config: &'a ChartConfig,
    ) -> Self {
        Self {
            result,
            pipeline,
            config,
            expanded: false,
            modal_expansion: false,
            split_view: false,
            palette_epoch: 0,
            export_open: false,
            show_export: true,
            wrap_toolbar: false,
            overlay_status: None,
            callbacks: Default::default(),
            on_export: None,
            on_data_point_click: None,
            axis_slot: None,
            renderer_factory: None,
        }
    }

    crate::ui::setters! {
        pub expanded: bool;
        pub(crate) modal_expansion: bool;
        pub split_view: bool;
        pub palette_epoch: u32;
        pub export_open: bool;
        pub(crate) show_export: bool;
        pub(crate) wrap_toolbar: bool;
    }

    pub fn on_export(mut self, f: impl Fn(&mut S, ExportFormat) + 'static) -> Self {
        self.on_export = Some(Rc::new(move |state, _, format| f(state, format)));
        self
    }

    pub fn on_export_tx(
        mut self,
        f: impl Fn(&mut S, &mut rune::Tx, ExportFormat) + 'static,
    ) -> Self {
        self.on_export = Some(Rc::new(f));
        self
    }

    crate::ui::callbacks! {
        on_data_point_click(&mut S, usize);
    }

    pub fn axis_configurator(
        mut self,
        f: impl for<'b> Fn(&'b AxisSlot<'b, S>) -> El + 'static,
    ) -> Self {
        self.axis_slot = Some(Rc::new(f));
        self
    }

    pub fn renderer_factory(
        mut self,
        f: impl Fn(ChartType) -> Box<dyn ChartRenderer<S> + 'static> + 'static,
    ) -> Self {
        self.renderer_factory = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let fields = self.pipeline.infer_fields(self.result);
        let recommendation = self.pipeline.recommend(&fields, self.result.rows.len());
        let chart_result = truncate(self.result);
        let transform = self.pipeline.transform(&chart_result, self.config);
        let render_config = render_config(self.config, &transform.series_keys);
        let show_split = self.split_view && self.config.y_axes.len() > 1;
        let split_configs: Vec<ChartConfig> = if show_split {
            self.config
                .y_axes
                .iter()
                .map(|y_key| ChartConfig {
                    y_axes: vec![y_key.clone()],
                    ..render_config.clone()
                })
                .collect()
        } else {
            Vec::new()
        };

        if self.result.rows.is_empty() {
            return ChartEmptyState::new(ChartEmptyReason::NoData).build(dark);
        }
        if !fields
            .iter()
            .any(|f| f.inferred_type == InferredFieldType::Numeric)
        {
            return ChartEmptyState::new(ChartEmptyReason::NoNumericField).build(dark);
        }

        let derived = Derived {
            fields,
            recommendation,
            transform,
            render_config,
            show_empty_canvas: self.config.y_axes.is_empty(),
            show_split,
            split_configs,
        };

        let k = kit(dark);
        let page = col()
            .key(ROOT_KEY)
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(self.toolbar(dark, layer))
            .children(
                (!self.expanded || !self.modal_expansion).then(|| self.body(k, dark, &derived)),
            );
        if self.expanded {
            layer.push(self.overlay(k, dark, &derived));
        }
        page
    }

    fn toolbar(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let mut toolbar = ChartToolbar::<S>::new(self.config)
            .split_view(self.split_view)
            .export_open(self.export_open)
            .show_export(self.show_export);
        if let Some(on_change) = self.callbacks.on_change.clone() {
            toolbar = toolbar.on_change(move |s: &mut S, c| on_change(s, c));
        }
        if let Some(on_toggle_split) = self.callbacks.on_toggle_split.clone() {
            toolbar = toolbar.on_toggle_split(move |s: &mut S| on_toggle_split(s));
        }
        if let Some(on_expand) = self.callbacks.on_expand.clone() {
            toolbar = toolbar.on_expand(move |s: &mut S| on_expand(s));
        }
        if let Some(on_export_toggle) = self.callbacks.on_export_toggle.clone() {
            toolbar = toolbar.on_export_toggle(move |s: &mut S| on_export_toggle(s));
        }
        if let Some(on_export_close) = self.callbacks.on_export_close.clone() {
            toolbar = toolbar.on_export_close(move |s: &mut S| on_export_close(s));
        }
        if let Some(on_export) = self.on_export.clone() {
            toolbar = toolbar.on_export_tx(move |s: &mut S, tx, format| on_export(s, tx, format));
        }
        let toolbar = toolbar.build(dark, layer);
        if self.wrap_toolbar {
            toolbar.flex_wrap()
        } else {
            toolbar
        }
    }

    fn body(&self, k: &Kit, dark: bool, d: &Derived) -> El {
        row()
            .key(BODY_KEY)
            .flex_pane()
            .child(self.axis_panel(k, d))
            .child(self.area(k, dark, d))
    }

    fn axis_panel(&self, k: &Kit, d: &Derived) -> El {
        if let Some(slot) = self.axis_slot.as_ref() {
            let ctx = AxisSlot {
                fields: &d.fields,
                config: self.config,
                recommendation: d.recommendation.as_ref(),
                on_change: self.callbacks.on_change.clone(),
            };
            return slot(&ctx);
        }
        col()
            .key(AXIS_SLOT_KEY)
            .w(AXIS_SLOT_W)
            .min_w(0.0)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .child(
                crate::ui::typography::secondary(k, "AxisConfigurator not ported")
                    .key(AXIS_SLOT_NOTE_KEY)
                    .wrap(),
            )
    }

    fn area(&self, k: &Kit, dark: bool, d: &Derived) -> El {
        let mut area = crate::ui::layout::split_column(AREA_KEY)
            .min_h(0.0)
            .scroll(ScrollSpec::default());
        if d.show_empty_canvas {
            area = area.child(ChartEmptyState::new(ChartEmptyReason::NoConfig).build(dark));
        } else if d.show_split {
            area = area.child(self.split_grid(k, dark, d));
        } else {
            let mount = format!("chart-view-canvas-{}", self.palette_epoch);
            area = area.child(self.canvas_mount(
                dark,
                &d.render_config,
                &d.transform.data,
                false,
                mount,
                true,
            ));
        }
        area
    }

    fn split_grid(&self, k: &Kit, dark: bool, d: &Derived) -> El {
        let mut grid = el()
            .key(SPLIT_GRID_KEY)
            .w_full()
            .equal_columns(SPLIT_COLUMNS)
            .gap(SPLIT_GAP)
            .padding(SPLIT_PAD)
            .min_h(d.split_configs.len() as f32 * TILE_MIN_H_BASE);
        for sc in &d.split_configs {
            let axis = sc.y_axes[0].clone();
            let mount = format!("chart-view-tile-canvas-{}-{axis}", self.palette_epoch);
            let tile = col()
                .key(format!("chart-view-tile-{axis}"))
                .h(TILE_H)
                .min_w(0.0)
                .radius(k.radius.sm)
                .border(1.0, k.c.border_base)
                .child(self.canvas_mount(dark, sc, &d.transform.data, true, mount, true))
                .child(
                    k.muted_text(axis.clone(), k.ty.small_medium)
                        .key(format!("chart-view-tile-chip-{axis}"))
                        .absolute(CHIP_X, CHIP_Y),
                );
            grid = grid.child(tile);
        }
        grid
    }

    fn canvas_mount(
        &self,
        dark: bool,
        config: &ChartConfig,
        data: &[ChartDataPoint],
        compact: bool,
        mount_key: String,
        with_click: bool,
    ) -> El {
        let mut canvas = ChartCanvas::<S>::new(config, data)
            .dark(dark)
            .compact(compact);
        if with_click {
            if let Some(on_click) = self.on_data_point_click.clone() {
                canvas = canvas.on_data_point_click(move |s: &mut S, i| on_click(s, i));
            }
        }
        if let Some(factory) = self.renderer_factory.clone() {
            canvas = canvas.renderer_factory(move |t| factory(t));
        }
        crate::ui::layout::full_column(mount_key)
            .flex_pane()
            .child(canvas.build())
    }

    crate::ui::setters! {
        pub(crate) overlay_status: Option<(&'static str, String)>;
    }

    fn overlay(&self, k: &Kit, dark: bool, d: &Derived) -> El {
        let c = &k.c;
        let close = close_button(k).on_optional_press(&self.callbacks.on_close);
        let overlay = col()
            .key(OVERLAY_KEY)
            .pin(Some(0.0), Some(OVERLAY_TOP), Some(0.0), Some(0.0))
            .role("dialog")
            .label(t("chart.expandTitle"))
            .fill(k.alpha(c.bg_base, OVERLAY_BG_ALPHA))
            .child(
                crate::ui::layout::control_group(OVERLAY_BAR_KEY, BAR_GAP)
                    .border_sides([0.0, 0.0, 1.0, 0.0], c.border_base)
                    .px(BAR_PAD_X)
                    .py(BAR_PAD_Y)
                    .child(
                        text(t("chart.expandTitle"))
                            .key(OVERLAY_TITLE_KEY)
                            .font(k.ty.body_medium)
                            .color(c.text_strong),
                    )
                    .child(el().key(OVERLAY_SPACER_KEY).flex_width())
                    .children(self.overlay_status.as_ref().map(|(key, message)| {
                        text(message.clone())
                            .key(*key)
                            .role("status")
                            .font(k.ty.text_xsmall)
                            .color(c.text_muted)
                    }))
                    .children(
                        self.show_export
                            .then(|| self.export_button(k, OVERLAY_PNG_KEY, ExportFormat::Png)),
                    )
                    .children(
                        self.show_export
                            .then(|| self.export_button(k, OVERLAY_SVG_KEY, ExportFormat::Svg)),
                    )
                    .children(self.show_export.then(|| separator(c.border_base)))
                    .child(close),
            )
            .child(
                row()
                    .key(OVERLAY_CONTENT_KEY)
                    .flex_pane()
                    .child(self.axis_panel(k, d))
                    .child(
                        crate::ui::layout::split_column(OVERLAY_AREA_KEY)
                            .min_h(0.0)
                            .child(self.canvas_mount(
                                dark,
                                &d.render_config,
                                &d.transform.data,
                                false,
                                format!("chart-view-expand-canvas-{}", self.palette_epoch),
                                false,
                            )),
                    ),
            );
        if let Some(on_close) = self
            .callbacks
            .on_close
            .clone()
            .filter(|_| self.modal_expansion)
        {
            overlay.modal(false, move |state: &mut S| on_close(state))
        } else {
            overlay
        }
    }

    fn export_button(&self, k: &Kit, key: &str, format: ExportFormat) -> El {
        let c = &k.c;
        let label = format.menu_label();
        let mut button = crate::ui::button::hinted_action(key, label)
            .items_center()
            .px(BUTTON_PAD_X)
            .py(BUTTON_PAD_Y)
            .radius(crate::ui::BUTTON_RADIUS)
            .focus_ring(2.0, 2.0, c.border_focus)
            .hover_group()
            .hover(c.hover)
            .child(
                text(label)
                    .key(format!("{key}-label"))
                    .font(k.ty.text_xsmall)
                    .color(c.text_muted)
                    .group_color(c.text_weak),
            );
        if let Some(on_export) = self.on_export.clone() {
            button = button.on_press(move |s: &mut S, tx: &mut rune::Tx| on_export(s, tx, format));
        }
        button
    }
}

struct Derived {
    fields: Vec<ChartField>,
    recommendation: Option<ChartRecommendation>,
    transform: TransformResult,
    render_config: ChartConfig,
    show_empty_canvas: bool,
    show_split: bool,
    split_configs: Vec<ChartConfig>,
}

fn separator(color: rune::Color) -> El {
    el().key(OVERLAY_SEP_KEY)
        .ml(SEP_MX)
        .mr(SEP_MX)
        .h(SEP_H)
        .w(SEP_W)
        .fill(color)
        .a11y_hidden()
}

fn close_button(k: &Kit) -> El {
    let c = &k.c;
    let label = t("chart.collapse");
    crate::ui::button::hinted_action(OVERLAY_CLOSE_KEY, label)
        .items_center()
        .px(BUTTON_PAD_X)
        .py(BUTTON_PAD_Y)
        .radius(crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, c.border_focus)
        .hover_group()
        .hover(c.hover)
        .child(
            icon(&ICON_MINIMIZE_2, ICON_SIZE)
                .key(format!("{OVERLAY_CLOSE_KEY}-icon"))
                .color(c.text_muted)
                .group_color(c.text_weak),
        )
}
