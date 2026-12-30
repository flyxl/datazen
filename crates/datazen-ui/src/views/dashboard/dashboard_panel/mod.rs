//! Shared dashboard editor models and the add-report card.
use super::chart_widget_tile::TileViewMode;
use crate::components::chart::chart_canvas::ChartConfig;
use crate::{i18n::t, icons::ICON_PLUS};
use rune::{col, icon, text, El, TextStyle};
use rune_kit::Kit;

pub(in crate::views) const DASHBOARD_CARD_MIN_H: f32 = 320.0;

pub use datazen_ui_api::WidgetLayout as WidgetLayoutVm;

/// React `RefreshMode` (`'manual' | 'onOpen' | 'interval'`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RefreshModeVm {
    #[default]
    Manual,
    OnOpen,
    Interval,
}

impl RefreshModeVm {
    /// Parse the wire spelling (`onOpen`, the camel-case literal).
    pub fn from_str(value: &str) -> Self {
        match value {
            "onOpen" => Self::OnOpen,
            "interval" => Self::Interval,
            _ => Self::Manual,
        }
    }
}

/// React `RefreshPolicy`; the default is React's `DEFAULT_REFRESH`
/// (`{ mode: 'manual' }`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefreshPolicyVm {
    pub mode: RefreshModeVm,
    pub refresh_sec: Option<u32>,
}

/// React `DashboardWidget`, the panel-flavoured slice: the T069 tile's
/// fields plus the panel's own business (`workflowId`, `layout`, `refresh`).
#[derive(Clone, Debug, PartialEq)]
pub struct PanelWidgetVm {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub view_mode: TileViewMode,
    pub chart_config: Option<ChartConfig>,
    pub layout: WidgetLayoutVm,
    pub refresh: RefreshPolicyVm,
    pub enabled: bool,
}

/// React `editorHiddenSql` (`{ connectionId, sql }`) — also the T201 seam's
/// `hiddenSql` prop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenSqlVm {
    pub connection_id: String,
    pub sql: String,
}

/// The slice of React's `WorkflowListItem` the panel stores for the editor
/// drawer (T201 extends it when it lands).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowListItemVm {
    pub id: String,
    pub name: String,
}

/// The containing page owns the action, keyboard handling and focus transfer.
pub(in crate::views) fn add_widget_control(k: &Kit, width: f32) -> El {
    col()
        .key("dashboard-add-widget")
        .w(width) // the grid stretch (the 1fr simplification)
        .min_h(DASHBOARD_CARD_MIN_H) // min-h-[320px]
        .items_center()
        .justify_center()
        .gap(12.0) // gap-3
        .radius(k.radius.lg) // rounded-lg
        .border(2.0, k.alpha(k.c.border_base, 0.6)) // border-2 border-edge/60
        .child(
            icon(&ICON_PLUS, 32.0) // h-8 w-8
                .key("dashboard-add-widget-icon")
                .color(k.c.text_muted)
                .opacity(0.6), // React opacity-60
        )
        .child(
            text(t("dashboard.addWidget"))
                .key("dashboard-add-widget-text")
                .font(TextStyle::new(14.0, 400.0)) // text-sm
                .color(k.c.text_muted) // text-fg-muted
                .group_color(k.c.text_accent), // hover:text-accent
        )
        .role("button")
        .label(t("dashboard.addWidget"))
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover_group()
        .hover(k.alpha(k.c.bg_accent, 0.05))
}
