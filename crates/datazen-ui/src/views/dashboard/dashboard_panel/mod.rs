use crate::{i18n::t, icons::ICON_PLUS};
use rune::{col, icon, text, El, TextStyle};
use rune_kit::Kit;

pub(in crate::views) const DASHBOARD_CARD_MIN_H: f32 = 320.0;

pub use datazen_ui_api::dashboard_types::{
    DashboardWidget as PanelWidgetVm, RefreshMode as RefreshModeVm,
    RefreshPolicy as RefreshPolicyVm, WidgetLayout as WidgetLayoutVm,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenSqlVm {
    pub connection_id: String,
    pub sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowListItemVm {
    pub id: String,
    pub name: String,
}

pub(in crate::views) fn add_widget_control(k: &Kit, width: f32) -> El {
    col()
        .key("dashboard-add-widget")
        .w(width)
        .min_h(DASHBOARD_CARD_MIN_H)
        .items_center()
        .justify_center()
        .gap(12.0)
        .radius(k.radius.lg)
        .border(2.0, k.alpha(k.c.border_base, 0.6))
        .child(
            icon(&ICON_PLUS, 32.0)
                .key("dashboard-add-widget-icon")
                .color(k.c.text_muted)
                .opacity(0.6),
        )
        .child(
            text(t("dashboard.addWidget"))
                .key("dashboard-add-widget-text")
                .font(TextStyle::new(14.0, 400.0))
                .color(k.c.text_muted)
                .group_color(k.c.text_accent),
        )
        .role("button")
        .label(t("dashboard.addWidget"))
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover_group()
        .hover(k.alpha(k.c.bg_accent, 0.05))
}
