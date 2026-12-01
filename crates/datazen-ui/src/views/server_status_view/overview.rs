//! Dashboard tab: the data-driven metric-card grid and full-size chart cards.
//!
//! React derives both from the status/history snapshots and hides a card whose
//! backing field is absent. Each chart consumes the real sampled history via
//! the shared line or area renderer.

use std::collections::BTreeMap;

use crate::components::chart::{
    chart_canvas::{ChartCanvas, ChartConfig, ChartDataPoint, ChartType, ChartValue},
    renderers::NativeChartRenderers,
};
use rune::{col, icon, row, text, El};
use rune_kit::Kit;

use crate::i18n::t;
use crate::icons::{
    ICON_ACTIVITY, ICON_ALERT_TRIANGLE, ICON_ARROW_DOWN_RIGHT, ICON_ARROW_UP_RIGHT, ICON_CLOCK,
    ICON_CONNECTIONS, ICON_FILES, ICON_GAUGE, ICON_HARD_DRIVE, ICON_USERS, ICON_ZAP,
};
use crate::ui::kit::kit;

use super::format::{
    card_rate_from_history, format_byte_rate, format_bytes, format_uptime, latest_series_value,
    number_from,
};
use super::{ServerStatusVm, StatusValue, TrendPointVm};

#[allow(dead_code)] // render VM; consumed by the card grid and tests.
pub struct MetricCardVm {
    pub key: &'static str,
    pub label: String,
    pub value: String,
    pub glyph: &'static rune::Icon,
    pub color: &'static str,
}

/// React `cards`: 11 definitions, filtered to those with backing data.
#[allow(dead_code)] // pure projection; consumed by the overview and tests.
pub fn metric_cards(vm: &ServerStatusVm) -> Vec<MetricCardVm> {
    let status = match &vm.status {
        Some(status) => status,
        None => return Vec::new(),
    };
    let field = |key: &str| status.get(key).cloned().unwrap_or(StatusValue::Null);
    let history = &vm.history;
    let latest = |key: &str| latest_series_value(history.get(key).map(Vec::as_slice));
    let mut cards = Vec::new();

    let qps = card_rate_from_history(history, "qps", &field("qps"));
    if qps != "—" {
        cards.push(MetricCardVm {
            key: "qps",
            label: t("common.queriesPerSec").to_owned(),
            value: qps,
            glyph: &ICON_ACTIVITY,
            color: "#34d399",
        });
    }
    if let Some(connections) = number_from(&field("connections")) {
        let value = match number_from(&field("maxConnections")) {
            Some(max) => format!("{} / {}", fmt_num(connections), fmt_num(max)),
            None => fmt_num(connections),
        };
        cards.push(MetricCardVm {
            key: "connections",
            label: t("serverStatus.connections").to_owned(),
            value,
            glyph: &ICON_USERS,
            color: "#60a5fa",
        });
    }
    let cache = field("cacheHitRatio");
    let innodb = field("innodbHitRatio");
    if !cache.is_absent() || !innodb.is_absent() {
        let value = if !cache.is_absent() {
            cache.display()
        } else {
            innodb.display()
        };
        cards.push(MetricCardVm {
            key: "cacheHit",
            label: t("serverStatus.cacheHitRatio").to_owned(),
            value,
            glyph: &ICON_CONNECTIONS,
            color: "#a78bfa",
        });
    }
    if let Some(active) = number_from(&field("activeQueries")) {
        cards.push(MetricCardVm {
            key: "activeQueries",
            label: t("serverStatus.activeQueries").to_owned(),
            value: fmt_num(active),
            glyph: &ICON_ZAP,
            color: "#fbbf24",
        });
    }
    if let Some(net_in) = latest("netIn") {
        cards.push(MetricCardVm {
            key: "netIn",
            label: t("serverStatus.networkIn").to_owned(),
            value: format_byte_rate(net_in),
            glyph: &ICON_ARROW_DOWN_RIGHT,
            color: "#22d3ee",
        });
    }
    if let Some(net_out) = latest("netOut") {
        cards.push(MetricCardVm {
            key: "netOut",
            label: t("serverStatus.networkOut").to_owned(),
            value: format_byte_rate(net_out),
            glyph: &ICON_ARROW_UP_RIGHT,
            color: "#22d3ee",
        });
    }
    if let Some(deadlocks) = number_from(&field("deadlocks")) {
        cards.push(MetricCardVm {
            key: "deadlocks",
            label: t("serverStatus.deadlocks").to_owned(),
            value: fmt_num(deadlocks),
            glyph: &ICON_ALERT_TRIANGLE,
            color: "#fb7185",
        });
    }
    if let Some(temp_files) = number_from(&field("tempFiles")) {
        cards.push(MetricCardVm {
            key: "tempFiles",
            label: t("serverStatus.tempFiles").to_owned(),
            value: fmt_num(temp_files),
            glyph: &ICON_FILES,
            color: "#fb923c",
        });
    }
    if let Some(slow) = number_from(&field("slowQueries")) {
        cards.push(MetricCardVm {
            key: "slowQueries",
            label: t("serverStatus.slowQueries").to_owned(),
            value: fmt_num(slow),
            glyph: &ICON_ALERT_TRIANGLE,
            color: "#fb7185",
        });
    }
    if let Some(wal) = number_from(&field("walBytes")) {
        cards.push(MetricCardVm {
            key: "walRate",
            label: t("serverStatus.walRate").to_owned(),
            value: format_bytes(wal),
            glyph: &ICON_HARD_DRIVE,
            color: "#38bdf8",
        });
    }
    if let Some(uptime) = number_from(&field("uptimeSeconds")) {
        cards.push(MetricCardVm {
            key: "uptime",
            label: t("serverStatus.uptime").to_owned(),
            value: format_uptime(uptime),
            glyph: &ICON_CLOCK,
            color: "#22d3ee",
        });
    }
    cards
}

/// JS `String(number)`: integers without a trailing `.0`.
fn fmt_num(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

#[allow(dead_code)] // render VM; consumed by the chart grid and tests.
pub struct ChartCardVm {
    pub key: &'static str,
    pub label: String,
    pub series_keys: Vec<String>,
    pub series_labels: Vec<String>,
    pub chart_type: &'static str,
    pub full_width: bool,
}

fn has_series(vm: &ServerStatusVm, keys: &[&str]) -> bool {
    keys.iter().any(|key| {
        vm.history
            .get(*key)
            .is_some_and(|series| !series.is_empty())
    })
}

/// React `chartCards`: 9 definitions gated by backing history series, in React's
/// push order. Command labels come from `serverStatus.cmd{cap(c)}`.
#[allow(dead_code)] // pure projection; consumed by the overview and tests.
pub fn chart_cards(vm: &ServerStatusVm) -> Vec<ChartCardVm> {
    let mut cards = Vec::new();
    if has_series(vm, &["qps"]) {
        cards.push(ChartCardVm {
            key: "transactions",
            label: t("common.queriesPerSec").to_owned(),
            series_keys: vec!["qps".to_owned()],
            series_labels: vec![t("serverStatus.trendTotal").to_owned()],
            chart_type: "area",
            full_width: false,
        });
    }
    if has_series(vm, &["sessionTotal", "sessionActive", "sessionIdle"]) {
        cards.push(ChartCardVm {
            key: "sessionsState",
            label: t("serverStatus.chartServerSessions").to_owned(),
            series_keys: ["sessionTotal", "sessionActive", "sessionIdle"]
                .map(str::to_owned)
                .to_vec(),
            series_labels: [
                t("serverStatus.trendTotal"),
                t("serverStatus.trendActive"),
                t("serverStatus.trendIdle"),
            ]
            .map(str::to_owned)
            .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(vm, &["sessions"]) {
        cards.push(ChartCardVm {
            key: "sessions",
            label: t("serverStatus.chartSessions").to_owned(),
            series_keys: vec!["sessions".to_owned()],
            series_labels: vec![t("serverStatus.chartSessions").to_owned()],
            chart_type: "area",
            full_width: false,
        });
    }
    if has_series(vm, &["netIn", "netOut"]) {
        cards.push(ChartCardVm {
            key: "netTraffic",
            label: t("serverStatus.chartNetIn").to_owned(),
            series_keys: ["netIn", "netOut"].map(str::to_owned).to_vec(),
            series_labels: [t("serverStatus.networkIn"), t("serverStatus.networkOut")]
                .map(str::to_owned)
                .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(
        vm,
        &["cmd_select", "cmd_insert", "cmd_update", "cmd_delete"],
    ) {
        cards.push(ChartCardVm {
            key: "commands",
            label: t("serverStatus.chartCommands").to_owned(),
            series_keys: ["select", "insert", "update", "delete"]
                .map(|s| format!("cmd_{s}"))
                .to_vec(),
            series_labels: ["select", "insert", "update", "delete"]
                .map(|s| {
                    let mut capitalized = s.to_owned();
                    if let Some(first) = capitalized.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    t(&format!("serverStatus.cmd{capitalized}")).to_owned()
                })
                .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(vm, &["blksRead", "blksHit"]) {
        cards.push(ChartCardVm {
            key: "blockIO",
            label: t("serverStatus.chartBlockIO").to_owned(),
            series_keys: ["blksRead", "blksHit"].map(str::to_owned).to_vec(),
            series_labels: [
                t("serverStatus.trendBlockRead"),
                t("serverStatus.trendBlockHit"),
            ]
            .map(str::to_owned)
            .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(vm, &["tupInserted", "tupUpdated", "tupDeleted"]) {
        cards.push(ChartCardVm {
            key: "tupleWrite",
            label: t("serverStatus.chartTupleWrite").to_owned(),
            series_keys: ["tupInserted", "tupUpdated", "tupDeleted"]
                .map(str::to_owned)
                .to_vec(),
            series_labels: [
                t("serverStatus.cmdInsert"),
                t("serverStatus.cmdUpdate"),
                t("serverStatus.cmdDelete"),
            ]
            .map(str::to_owned)
            .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(vm, &["tupFetched", "tupReturned"]) {
        cards.push(ChartCardVm {
            key: "tupleRead",
            label: t("serverStatus.chartTupleRead").to_owned(),
            series_keys: ["tupFetched", "tupReturned"].map(str::to_owned).to_vec(),
            series_labels: [
                t("serverStatus.trendFetched"),
                t("serverStatus.trendReturned"),
            ]
            .map(str::to_owned)
            .to_vec(),
            chart_type: "line",
            full_width: false,
        });
    }
    if has_series(vm, &["commits", "rollbacks"]) {
        cards.push(ChartCardVm {
            key: "txRate",
            label: t("serverStatus.chartTransactions").to_owned(),
            series_keys: ["commits", "rollbacks"].map(str::to_owned).to_vec(),
            series_labels: [
                t("serverStatus.trendCommit"),
                t("serverStatus.trendRollback"),
            ]
            .map(str::to_owned)
            .to_vec(),
            chart_type: "area",
            full_width: true,
        });
    }
    cards
}

/// Point count a chart would receive from `toChartData` (the union of sample
/// timestamps across its series).
#[allow(dead_code)] // pure helper; consumed by the chart grid and tests.
pub fn chart_point_count(vm: &ServerStatusVm, card: &ChartCardVm) -> usize {
    let mut stamps = std::collections::BTreeSet::new();
    for key in &card.series_keys {
        if let Some(series) = vm.history.get(key) {
            for point in series {
                stamps.insert(point.t);
            }
        }
    }
    stamps.len()
}

/// Build the dashboard body: metric grid + the chart section when populated.
pub(super) fn build<S: 'static>(
    vm: &ServerStatusVm,
    renderers: &BTreeMap<&'static str, NativeChartRenderers>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut body = col()
        .key("server-status-dashboard")
        .w_full()
        .min_w(0.0)
        .gap(12.0);

    let cards = metric_cards(vm);
    if !cards.is_empty() {
        let mut grid = row()
            .key("server-status-cards")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .equal_columns(4);
        for card in cards {
            grid = grid.child(metric_card(&card, k));
        }
        body = body.child(grid);
    }

    let chart_cards = chart_cards(vm);
    if !chart_cards.is_empty() {
        body = body.child(
            row()
                .key("server-status-chart-title")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(&ICON_ACTIVITY, 14.0).color(k.c.text_muted))
                .child(
                    text(t("serverStatus.chartTitle"))
                        .font(k.ty.text_small)
                        .color(k.c.text_base),
                ),
        );
        let mut grid = col()
            .key("server-status-charts")
            .w_full()
            .min_w(0.0)
            .gap(12.0);
        let (wide, normal): (Vec<_>, Vec<_>) = chart_cards.iter().partition(|card| card.full_width);
        let render = |card: &ChartCardVm| {
            chart_card::<S>(
                vm,
                card,
                renderers.get(card.key).cloned().unwrap_or_default(),
                k,
                dark,
            )
        };
        let normal_grid = row()
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .equal_columns(2)
            .children(normal.into_iter().map(render));
        grid = grid
            .child(normal_grid)
            .children(wide.into_iter().map(render));
        body = body.child(grid);
    }
    body
}

fn metric_card(card: &MetricCardVm, k: &Kit) -> El {
    row()
        .key(format!("server-status-card-{}", card.key))
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .padding(12.0)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .radius(8.0)
        .child(
            icon(card.glyph, 16.0)
                .color(rune::color::hex(card.color).unwrap_or(k.c.icon_accent))
                .shrink()
                .a11y_hidden(),
        )
        .child(
            col()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(card.label.clone())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .truncate(),
                )
                .child(
                    text(card.value.clone())
                        .key(format!("server-status-card-value-{}", card.key))
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .truncate(),
                ),
        )
        .help(card.label.clone())
}

fn chart_card<S: 'static>(
    vm: &ServerStatusVm,
    card: &ChartCardVm,
    renderers: NativeChartRenderers,
    k: &Kit,
    dark: bool,
) -> El {
    let panel = col()
        .key(format!("server-status-chart-{}", card.key))
        .w_full()
        .min_w(0.0)
        .min_h(244.0)
        .gap(6.0)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .radius(8.0)
        .child(
            row()
                .key(format!("server-status-chart-head-{}", card.key))
                .w_full()
                .gap(8.0)
                .center_y()
                .px(12.0)
                .h(38.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .child(icon(&ICON_GAUGE, 14.0).color(k.c.text_muted))
                .child(
                    text(card.label.clone())
                        .font(k.ty.text_small)
                        .color(k.c.text_base),
                ),
        );
    let mut points = BTreeMap::<i64, ChartDataPoint>::new();
    for (key, label) in card.series_keys.iter().zip(&card.series_labels) {
        for sample in vm.history.get(key).into_iter().flatten() {
            points
                .entry(sample.t)
                .or_insert_with(|| {
                    ChartDataPoint::new().with("time", ChartValue::Number(sample.t as f64))
                })
                .insert(label.clone(), ChartValue::Number(sample.v));
        }
    }
    let axis = points
        .first_key_value()
        .zip(points.last_key_value())
        .map(|((first, _), (last, _))| {
            datazen_ui_api::compute_trend_time_axis(*first, *last, &Default::default())
        })
        .unwrap_or_default();
    let config = ChartConfig {
        chart_type: if card.chart_type == "area" {
            ChartType::Area
        } else {
            ChartType::Line
        },
        x_axis: Some("time".into()),
        y_axes: card.series_labels.clone(),
        show_legend: card.series_keys.len() > 1,
        time_domain: Some([axis.domain.0 as f64, axis.domain.1 as f64]),
        time_ticks: axis.ticks.into_iter().map(|tick| tick as f64).collect(),
        ..Default::default()
    };
    let points: Vec<_> = points.into_values().collect();
    let renderers = renderers.with_local_clock();
    panel.child(
        ChartCanvas::<S>::new(&config, &points)
            .dark(dark)
            .height(178.0)
            .renderer_factory(move |kind| renderers.renderer(kind))
            .build()
            .key(format!("server-status-chart-canvas-{}", card.key)),
    )
}

/// React `toChartData` union length, exposed for the pure tests.
#[allow(dead_code)] // pure helper; consumed by tests.
pub fn to_chart_point_count(
    keys: &[String],
    history: &std::collections::BTreeMap<String, Vec<TrendPointVm>>,
) -> usize {
    let mut stamps = std::collections::BTreeSet::new();
    for key in keys {
        if let Some(series) = history.get(key) {
            for point in series {
                stamps.insert(point.t);
            }
        }
    }
    stamps.len()
}
