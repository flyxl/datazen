
use crate::ui::prelude::*;

use crate::icons::ICON_CHART_COLUMN;

pub const EMPTY_KEY: &str = "chart-empty-state";
pub const EMPTY_ICON_KEY: &str = "chart-empty-state-icon";
pub const EMPTY_TEXT_KEY: &str = "chart-empty-state-text";

const ICON_SIZE: f32 = 48.0;
const GAP: f32 = 12.0;
const ICON_ALPHA: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartEmptyReason {
    NoNumericField,
    NoData,
    NoConfig,
}

impl ChartEmptyReason {
    crate::ui::choice_labels! {
        pub fn as_str;
        pub fn message_key;
        {
            NoNumericField => ("noNumericField", "chart.empty.noNumericField"),
            NoData => ("noData", "chart.empty.noData"),
            NoConfig => ("noConfig", "chart.empty.noConfig"),
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "noNumericField" => Some(Self::NoNumericField),
            "noData" => Some(Self::NoData),
            "noConfig" => Some(Self::NoConfig),
            _ => None,
        }
    }
}

pub struct ChartEmptyState {
    reason: ChartEmptyReason,
}

impl ChartEmptyState {
    pub fn new(reason: ChartEmptyReason) -> Self {
        Self { reason }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let muted = k.c.text_muted;
        crate::ui::layout::full_column(EMPTY_KEY)
            .flex_pane()
            .items_center()
            .justify_center()
            .gap(GAP)
            .child(
                icon(&ICON_CHART_COLUMN, ICON_SIZE)
                    .key(EMPTY_ICON_KEY)
                    .color(muted.alpha(ICON_ALPHA)),
            )
            .child(
                text(t(self.reason.message_key()))
                    .key(EMPTY_TEXT_KEY)
                    .font(k.ty.body)
                    .color(muted)
                    .wrap(),
            )
    }
}
