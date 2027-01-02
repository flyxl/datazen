
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::icons::ICON_SPARKLES;

pub const ROOT_KEY: &str = "er-diagram-legend";
pub const DECLARED_KEY: &str = "er-legend-declared";
pub const PREDICTED_KEY: &str = "er-legend-predicted";
pub const PREDICTED_COUNT_KEY: &str = "er-predicted-count";
pub const TOGGLE_KEY: &str = "er-diagram-toggle-prediction";

pub const PANEL_WIDTH: f32 = 224.0;
const SWATCH_WIDTH: f32 = 24.0;
const SWATCH_HEIGHT: f32 = 2.0;
pub const PREDICTED_DASH: (f32, f32) = dash_points(super::relation_style::ER_PREDICTED_DASH);

const fn dash_points(pattern: &str) -> (f32, f32) {
    let bytes = pattern.as_bytes();
    let mut on: f32 = 4.0;
    let mut off: f32 = 3.0;
    let mut index = 0;
    let mut seen_on = false;
    let mut value: f32 = 0.0;
    let mut any_digit = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_digit() {
            value = value * 10.0 + (byte - b'0') as f32;
            any_digit = true;
        } else if byte == b' ' && any_digit {
            if !seen_on {
                on = value;
                seen_on = true;
            } else {
                off = value;
            }
            value = 0.0;
            any_digit = false;
        }
        index += 1;
    }
    if any_digit {
        if !seen_on {
            on = value;
        } else {
            off = value;
        }
    }
    (on, off)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErRelationLegendVm {
    pub declared_count: usize,
    pub predicted_count: usize,
    pub prediction_enabled: bool,
}

fn declared_swatch(dark: bool) -> El {
    let k = kit(dark);
    row()
        .key("er-legend-declared-swatch")
        .w(SWATCH_WIDTH)
        .h(SWATCH_HEIGHT)
        .radius(1.0)
        .fill(k.c.text_accent)
        .child(
            row()
                .key("er-legend-declared-swatch-line")
                .w(SWATCH_WIDTH)
                .h(SWATCH_HEIGHT)
                .fill(k.c.text_accent),
        )
}

fn predicted_swatch(dark: bool) -> El {
    let k = kit(dark);
    let mut swatch = row()
        .key("er-legend-predicted-swatch")
        .w(SWATCH_WIDTH)
        .h(SWATCH_HEIGHT)
        .gap(PREDICTED_DASH.1);
    for index in 0..4 {
        swatch = swatch.child(
            row()
                .key(format!("er-legend-predicted-dash-{index}"))
                .w(PREDICTED_DASH.0)
                .h(SWATCH_HEIGHT)
                .radius(1.0)
                .fill(k.c.warning.fg),
        );
    }
    swatch
}

pub fn er_relation_legend<S: 'static>(
    vm: &ErRelationLegendVm,
    dark: bool,
    on_toggle: Option<Rc<dyn Fn(&mut S, bool) + 'static>>,
) -> El {
    let k = kit(dark);

    let declared = crate::ui::layout::aligned_row(DECLARED_KEY, 8.0)
        .child(declared_swatch(dark))
        .child(
            typography::compact(k, t("erDiagram.legendDeclared"))
                .key("er-legend-declared-label")
                .flex_width()
                .truncate()
                .help(t("erDiagram.legendDeclared")),
        )
        .child(
            typography::caption(k, vm.declared_count.to_string()).key("er-legend-declared-count"),
        );

    let mut predicted = row()
        .key(PREDICTED_KEY)
        .mt(4.0)
        .w_full()
        .gap(8.0)
        .center_y()
        .opacity(if vm.prediction_enabled { 1.0 } else { 0.6 })
        .child(predicted_swatch(dark))
        .child(
            text(t("erDiagram.legendPredicted"))
                .key("er-legend-predicted-label")
                .font(k.ty.text_xsmall)
                .color(if vm.prediction_enabled {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .flex_width()
                .truncate()
                .help(t("erDiagram.legendPredicted")),
        );
    predicted = predicted
        .child(typography::caption(k, vm.predicted_count.to_string()).key(PREDICTED_COUNT_KEY));

    let label = if vm.prediction_enabled {
        t("erDiagram.predictionOn")
    } else {
        t("erDiagram.predictionOff")
    };
    let mut button = crate::ui::button::small(
        label,
        if vm.prediction_enabled {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::Ghost
        },
    )
    .icon(&ICON_SPARKLES)
    .help(t("erDiagram.predictionToggleHint").to_owned());
    if let Some(on_toggle) = on_toggle {
        let requested = !vm.prediction_enabled;
        button = button.on_press(move |s: &mut S| on_toggle(s, requested));
    }
    let toggle = button
        .build(k)
        .press_on_return()
        .key(TOGGLE_KEY)
        .mt(8.0)
        .w_full()
        .checked(vm.prediction_enabled);

    col()
        .key(ROOT_KEY)
        .w(PANEL_WIDTH)
        .px(12.0)
        .py(8.0)
        .outlined(k, 8.0)
        .fill(k.c.surface_base.alpha(0.85))
        .backdrop_blur(8.0)
        .child(
            col().key("er-legend-title").mb(6.0).w_full().child(
                text(t("erDiagram.legendTitle").to_uppercase())
                    .key("er-legend-title-text")
                    .font(rune::TextStyle::new(11.0, 500.0).tracking(0.275))
                    .color(k.c.text_muted),
            ),
        )
        .child(declared)
        .child(predicted)
        .child(toggle)
}
