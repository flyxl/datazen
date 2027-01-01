//! The real chart in an expanded historical step.
use rune::Transition;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use crate::components::chart::{
    axis_configurator::AxisConfigurator,
    chart_canvas::ChartConfig,
    chart_view::{ChartView, OVERLAY_KEY},
    renderers::NativeChartRenderers,
};
use crate::icons::ICON_ALERT_TRIANGLE;
use crate::ui::prelude::*;

use super::{RenderCtx, StepUiSlots};
use crate::views::workflow::{result_chart::StepChartData, step_result_utils::StepRows};

const HEIGHT: f32 = 260.0;
const SAMPLE_LIMIT: usize = 1000;

/// One step's UI state, never shared with another historical report or run tab.
#[derive(Default)]
pub struct StepUi {
    pub expanded: bool,
    pub chart_mode: bool,
    config: Option<ChartConfig>,
    data: OnceCell<Box<StepChartData>>,
    renderers: OnceCell<NativeChartRenderers>,
    split: bool,
    full_screen: bool,
    axes_collapsed: Option<bool>,
    axis_open: Option<String>,
}

pub enum StepUiChange {
    ToggleStep,
    ShowChart(bool),
    Plot(ChartConfig),
    ToggleSplit,
    FullScreen(bool),
    AxesCollapsed(bool),
    AxisOpen(Option<String>),
}

impl StepUi {
    pub fn apply(&mut self, change: StepUiChange) {
        match change {
            StepUiChange::ToggleStep => self.expanded = !self.expanded,
            _ if !self.expanded => return,
            StepUiChange::ShowChart(show) => self.chart_mode = show,
            _ if !self.chart_mode => return,
            StepUiChange::Plot(config) => self.config = Some(config),
            StepUiChange::ToggleSplit => self.split = !self.split,
            StepUiChange::FullScreen(full) => {
                self.full_screen = full;
                self.axis_open = None;
            }
            StepUiChange::AxesCollapsed(collapsed) => {
                self.axes_collapsed = Some(collapsed);
                self.axis_open = None;
            }
            StepUiChange::AxisOpen(open) => self.axis_open = open,
        }
        if !self.expanded || !self.chart_mode {
            self.full_screen = false;
            self.axis_open = None;
        }
    }
}

pub(super) fn frame<S: 'static>(
    index: usize,
    preview: &StepRows<'_>,
    ui: &StepUi,
    slots: &StepUiSlots<S>,
    ctx: &RenderCtx,
    layer: &mut Vec<El>,
) -> El {
    let k = ctx.k;
    let mut frame = layout::full_column(ctx.step(index, "-chart"))
        .shrink()
        .mt(4.0)
        .outlined(k, k.radius.sm)
        .h(HEIGHT)
        .transition(Transition::none())
        .clip_soft(0.0);
    if preview.len() > SAMPLE_LIMIT {
        let warning = t("workflows.sampledWarning").replace("{limit}", &SAMPLE_LIMIT.to_string());
        frame = frame.child(
            layout::full_row(ctx.step(index, "-sampled-warning"))
                .shrink()
                .px(8.0)
                .py(2.0)
                .gap(4.0)
                .items_center()
                .fill(k.c.layer_01)
                .child(
                    icon(&ICON_ALERT_TRIANGLE, 10.0)
                        .key(ctx.step(index, "-sampled-warning-icon"))
                        .color(k.c.warning.fg),
                )
                .child(
                    text(warning)
                        .key(ctx.step(index, "-sampled-warning-text"))
                        .font(ctx.f10)
                        .color(k.c.warning.fg)
                        .wrap()
                        .min_w(0.0)
                        .shrink(),
                ),
        );
    }

    // A saved report is immutable. Keep the bounded chart projection for
    // this step instead of re-decoding JSON cells after every toolbar press.
    let plot = ui
        .data
        .get_or_init(|| Box::new(StepChartData::new(preview)));
    let config = plot.config(ui.config.as_ref());
    let recommendation = plot.recommendation.clone();
    let renderers = ui
        .renderers
        .get_or_init(NativeChartRenderers::default)
        .clone();
    let axis_change = Rc::clone(&slots.change);
    let dispatch = Rc::clone(&axis_change);
    let change = move |state: &mut S, action| {
        dispatch(state, index, action);
    };
    // The shared 208pt axis panel leaves no drawable plot in the default
    // sidebar. Only the inline history chart starts with its axes folded.
    let axes_collapsed = ui.axes_collapsed.unwrap_or(!ui.full_screen);
    let axis_scope = if ui.full_screen {
        OVERLAY_KEY.to_owned()
    } else {
        ctx.step(index, "-chart")
    };
    let axis_open = ui
        .axis_open
        .clone()
        .map(|key| (key, true))
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>();
    let axis_layers = Rc::new(RefCell::new(Vec::new()));
    let axis_targets = Rc::clone(&axis_layers);
    let dark = ctx.dark;

    let chart = ChartView::<S>::new(&plot.result, &plot.pipeline, &config)
        .renderer_factory(move |kind| renderers.renderer(kind))
        // This read-only history surface doesn't offer a destination picker.
        .show_export(false)
        .wrap_toolbar(true)
        .split_view(ui.split)
        .expanded(ui.full_screen)
        .modal_expansion(true)
        .on_change({
            let change = change.clone();
            move |s, config| change(s, StepUiChange::Plot(config))
        })
        .on_toggle_split({
            let change = change.clone();
            move |s| change(s, StepUiChange::ToggleSplit)
        })
        .on_expand({
            let change = change.clone();
            move |s| change(s, StepUiChange::FullScreen(true))
        })
        .on_close({
            let change = change.clone();
            move |s| change(s, StepUiChange::FullScreen(false))
        })
        .on_data_point_click({
            let change = change.clone();
            move |s, _| change(s, StepUiChange::ShowChart(false))
        })
        .axis_configurator(move |slot| {
            let focus_scope = axis_scope.clone();
            let axis_change = Rc::clone(&axis_change);
            let open = change.clone();
            let mut axes =
                AxisConfigurator::<S>::new(slot.fields, slot.config, recommendation.as_ref())
                    .collapsed(axes_collapsed)
                    .select_scope(&axis_scope)
                    .on_collapsed_tx(move |s, value, tx| {
                        if axis_change(s, index, StepUiChange::AxesCollapsed(value)) {
                            let next = if value {
                                "chart-axis-config-toggle"
                            } else {
                                "chart-axis-config-collapse"
                            };
                            tx.focus_in(focus_scope.clone(), next, tx.by_keys());
                        }
                    })
                    .on_select_open(axis_open.clone(), move |s, key, value| {
                        open(s, StepUiChange::AxisOpen(value.then(|| key.to_owned())))
                    });
            if let Some(change) = slot.on_change.clone() {
                axes = axes.on_change(move |s, config| change(s, config));
            }
            axes.build(dark, &mut axis_targets.borrow_mut())
        })
        .build(dark, layer);
    layer.append(&mut axis_layers.borrow_mut());
    frame.child(chart)
}
