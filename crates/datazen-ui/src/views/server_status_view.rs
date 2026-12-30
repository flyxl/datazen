//! Port of `packages/frontend/src/windows/connection/ServerStatusView.tsx`.
//!
//! React is a data-driven server dashboard: a header (connection/version, last
//! updated, auto-refresh select, manual refresh), three view tabs (dashboard /
//! variables / details), and four mutually exclusive bodies (loading, error,
//! empty, loaded). The Rune port keeps every test id, i18n key, card/chart/table
//! row, state and action: the snapshot load, tab change and refresh period are
//! [`ServerStatusAction`]s dispatched through an injected host port — no fake
//! IPC, interval or timer lives in the view.
//!
//! ## Keys
//!
//! `server-status-last-updated`, `server-dashboard-refresh` and the three
//! `server-view-tab-*` handles are React's test ids, kept verbatim (the tab
//! strip uses the `Tabs` base with key `server-view`). The `server-status-*`
//! keys name Rune-side handles for cards, charts and table rows. Navigator owns
//! the snapshot and polling, and supplies the stateful Rune chart renderers.

use crate::ui::bind_action as emit;
use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography;
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{icon, row, El, ScrollSpec};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::icons::{ICON_CLOCK, ICON_GAUGE, ICON_LOADER2, ICON_REFRESH};
use crate::ui::copyable::CopyableError;
use crate::ui::kit::kit;
use crate::ui::select::Select;
use crate::ui::tabs::{TabItem, Tabs};

mod format;
mod overview;
mod tables;

pub use format::{
    format_byte_rate, format_bytes, format_clock, format_rate, format_uptime, format_value,
    label_for_key, latest_series_value, metric_label_key, number_from, AUTO_REFRESH_OPTIONS,
    DETAIL_ORDER,
};
pub use overview::{
    chart_cards, chart_point_count, metric_cards, to_chart_point_count, ChartCardVm, MetricCardVm,
};
pub use tables::detail_rows;

use overview::build as build_dashboard;
use tables::{details, variables};

const ROOT: &str = "server-status-view";
pub const LAST_UPDATED_KEY: &str = "server-status-last-updated";
pub const REFRESH_KEY: &str = "server-dashboard-refresh";
pub const TABS_KEY: &str = "server-view";
pub const LOADING_KEY: &str = "server-status-loading";
pub const ERROR_KEY: &str = "server-status-error";
pub const EMPTY_KEY: &str = "server-status-empty";

/// React `StatusRecord` value: string | number | boolean | null.
#[derive(Clone, Debug, PartialEq)]
pub enum StatusValue {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

impl Default for StatusValue {
    fn default() -> Self {
        Self::Null
    }
}

impl StatusValue {
    /// React `value == null || value === ''` — rendered as an em dash.
    pub fn is_absent(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Str(value) => value.is_empty(),
            _ => false,
        }
    }

    /// React `String(value)` for display.
    pub fn display(&self) -> String {
        match self {
            Self::Str(value) => value.clone(),
            Self::Num(value) => {
                if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
                    format!("{}", *value as i64)
                } else {
                    format!("{value}")
                }
            }
            Self::Bool(value) => value.to_string(),
            Self::Null => "—".to_owned(),
        }
    }
}

/// React `StatusVariable` / `TrendPoint`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusVariableVm {
    pub name: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrendPointVm {
    pub t: i64,
    pub v: f64,
}

/// React `viewTab` union.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewTab {
    #[default]
    Dashboard,
    Variables,
    Details,
}

impl ViewTab {
    /// Narrow React's bare `Tabs` string through `SUB_TABS.find(...)`.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "dashboard" => Some(Self::Dashboard),
            "variables" => Some(Self::Variables),
            "details" => Some(Self::Details),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Variables => "variables",
            Self::Details => "details",
        }
    }
}

/// The full view snapshot the host fills each frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerStatusVm {
    pub db_session_id: String,
    pub connection_name: String,
    /// Whether `initialData.status` was present (React's `!initialData?.status`
    /// guard on the loading body).
    pub has_initial_status: bool,
    pub loading: bool,
    /// Only the manual refresh spins the button (React `buttonLoading`).
    pub button_loading: bool,
    pub last_updated_at: Option<i64>,
    pub error: String,
    pub status: Option<BTreeMap<String, StatusValue>>,
    pub variables: Vec<StatusVariableVm>,
    pub history: BTreeMap<String, Vec<TrendPointVm>>,
    pub auto_refresh: u64,
    /// Rune-only dropdown state for the auto-refresh select.
    pub auto_refresh_open: bool,
    pub view_tab: ViewTab,
}

/// Every host intent the view can emit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerStatusAction {
    /// Initial/session load and auto poll (`manual = false`).
    Load {
        db_session_id: String,
        manual: bool,
    },
    /// Manual refresh from the toolbar button.
    Refresh {
        db_session_id: String,
    },
    SetAutoRefresh(u64),
    ToggleAutoRefreshOptions,
    CloseAutoRefreshOptions,
    SelectTab(ViewTab),
}

type ActionFn<S> = Rc<dyn Fn(&mut S, ServerStatusAction) + 'static>;

/// Build the view into one `El`.
pub fn build<S: 'static>(vm: &ServerStatusVm, on_action: Option<ActionFn<S>>, dark: bool) -> El {
    build_with_charts(vm, on_action, &BTreeMap::new(), dark)
}

pub(crate) fn build_with_charts<S: 'static>(
    vm: &ServerStatusVm,
    on_action: Option<ActionFn<S>>,
    charts: &BTreeMap<&'static str, crate::components::chart::renderers::NativeChartRenderers>,
    dark: bool,
) -> El {
    // The three guard bodies are mutually exclusive, matching React's order.
    if vm.loading && vm.status.is_none() && !vm.has_initial_status {
        return loading_body(dark);
    }
    if !vm.error.is_empty() && vm.status.is_none() {
        return error_body::<S>(&vm.error, dark);
    }
    let status = match &vm.status {
        Some(status) => status,
        None => return empty_body(dark),
    };

    let k = kit(dark);
    let mut root = layout::full_column(ROOT).h_full().min_h(0.0).gap(0.0);

    // ── Header ──────────────────────────────────────────────────────────────
    let mut header = layout::full_row("server-status-header")
        .h(46.0)
        .shrink()
        .px(14.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(icon(&ICON_GAUGE, 16.0).color(k.c.success.fg).a11y_hidden())
        .child(typography::body(k, t("serverStatus.dashboardTitle")));
    if !vm.connection_name.is_empty() {
        header = header.child(
            row()
                .key("server-status-connection")
                .max_w(180.0)
                .shrink()
                .px(6.0)
                .py(2.0)
                .fill(k.c.layer_02)
                .radius(4.0)
                .help(vm.connection_name.clone())
                .child(
                    typography::compact(k, vm.connection_name.clone())
                        .shrink()
                        .truncate(),
                ),
        );
    }
    if let Some(version) = status.get("version").filter(|v| !v.is_absent()) {
        let version = version.display();
        header = header.child(
            row()
                .key("server-status-version")
                .max_w(560.0)
                .shrink()
                .px(6.0)
                .py(2.0)
                .fill(k.c.layer_02)
                .radius(4.0)
                .help(version.clone())
                .child(typography::caption(k, version).shrink().truncate()),
        );
    }
    header = header.child(row().grow(1.0));
    if let Some(updated) = vm.last_updated_at {
        header = header.child(
            layout::control_group(LAST_UPDATED_KEY, 4.0)
                .help(t("serverStatus.lastUpdatedTitle"))
                .child(icon(&ICON_CLOCK, 12.0).color(k.c.text_muted))
                .child(typography::caption(k, format_clock(updated))),
        );
    }
    let mut layer = Vec::new();
    header = header.child(auto_refresh_select(vm, &on_action, dark, &mut layer));
    header = header.child(refresh_button(vm, &on_action, dark));
    root = root.child(header);

    // ── Tabs (bar-only, same three test ids) ────────────────────────────────
    let items = vec![
        TabItem::new("dashboard", t("serverStatus.dashboardTitle")),
        TabItem::new("variables", t("serverStatus.statusVarsTitle")),
        TabItem::new("details", t("serverStatus.detailTitle")),
    ];
    let mut tabs = Tabs::new(TABS_KEY, items, vm.view_tab.as_str())
        .aria_label(t("serverStatus.dashboardTitle"));
    if let Some(on_action) = on_action.clone() {
        tabs = tabs.on_change(move |s: &mut S, id: String| {
            if let Some(tab) = ViewTab::from_id(&id) {
                on_action(s, ServerStatusAction::SelectTab(tab));
            }
        });
    }
    root = root.child(
        tabs.build(dark)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base),
    );

    // ── Active body ─────────────────────────────────────────────────────────
    let body = match vm.view_tab {
        ViewTab::Dashboard => build_dashboard::<S>(vm, charts, dark),
        ViewTab::Variables => variables(vm, dark),
        ViewTab::Details => details(vm, dark),
    };
    root.child(
        layout::pane("server-status-body")
            .padding(14.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(body),
    )
    .children(layer)
}

fn auto_refresh_select<S: 'static>(
    vm: &ServerStatusVm,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    let label = t("serverStatus.autoRefresh");
    let mut select = Select::from_pairs(
        "server-status-auto-refresh",
        AUTO_REFRESH_OPTIONS.map(|(value, key)| (value.to_string(), t(key))),
    )
    .selected_or(&vm.auto_refresh.to_string(), None)
    .label(label)
    .width(80.0)
    .open(vm.auto_refresh_open)
    .disabled(on_action.is_none())
    .on_toggle(emit(
        on_action,
        ServerStatusAction::ToggleAutoRefreshOptions,
    ))
    .on_close(emit(on_action, ServerStatusAction::CloseAutoRefreshOptions));
    if let Some(on_action) = on_action.clone() {
        select = select.on_choose(move |state: &mut S, value, _| {
            if let Ok(value) = value.parse() {
                on_action(state, ServerStatusAction::SetAutoRefresh(value));
            }
        });
    }
    row()
        .gap(6.0)
        .center_y()
        .child(typography::caption(k, label).a11y_hidden())
        .child(select.build(k, layer))
}

fn refresh_button<S: 'static>(
    vm: &ServerStatusVm,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut button = button::small(t("serverStatus.refresh"), ButtonVariant::Outline)
        .icon(if vm.button_loading {
            &ICON_LOADER2
        } else {
            &ICON_REFRESH
        })
        .disabled(vm.button_loading);
    if let Some(on_action) = on_action.clone() {
        let session = vm.db_session_id.clone();
        button = button.on_press(move |s: &mut S| {
            on_action(
                s,
                ServerStatusAction::Refresh {
                    db_session_id: session.clone(),
                },
            )
        });
    }
    button.build_keyed(k, REFRESH_KEY)
}

fn loading_body(dark: bool) -> El {
    let k = kit(dark);
    layout::full_column(LOADING_KEY)
        .h_full()
        .center()
        .gap(8.0)
        .child(icon(&ICON_LOADER2, 18.0).color(k.c.text_muted))
        .child(typography::secondary(k, t("serverStatus.loading")))
}

fn error_body<S: 'static>(error: &str, dark: bool) -> El {
    let k = kit(dark);
    layout::full_column(ERROR_KEY)
        .h_full()
        .center()
        .child(CopyableError::new("server-status-error-copy", error.to_owned()).build::<S>(k))
}

fn empty_body(dark: bool) -> El {
    let k = kit(dark);
    layout::full_column(EMPTY_KEY)
        .h_full()
        .center()
        .child(typography::secondary(k, t("serverStatus.empty")))
}
