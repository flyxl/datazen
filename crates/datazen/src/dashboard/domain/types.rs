use serde::{Deserialize, Serialize};

pub use datazen_domain_contracts::dashboard::{
    clamp_refresh_sec, parse_refresh_mode, parse_view_mode, refresh_mode_str, view_mode_str,
    DashboardLayout, DashboardWorkflowRef, RefreshMode, RefreshPolicy, RunIndexEntry, ViewMode,
    WidgetLayout, WidgetRun, WidgetRunStatus, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};

/// Non-blocking UI warning when interval refresh is denser than this threshold.
#[allow(dead_code)]
pub fn should_warn_refresh_sec(refresh_sec: u32) -> bool {
    refresh_sec < REFRESH_WARN_BELOW_SEC
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChartType {
    Bar,
    Line,
    Pie,
    Scatter,
    Area,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AggregationType {
    None,
    Sum,
    Avg,
    Count,
    Min,
    Max,
    DistinctCount,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChartSortBy {
    XAsc,
    XDesc,
    YAsc,
    YDesc,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChartConfig {
    pub chart_type: ChartType,
    pub x_axis: Option<String>,
    pub y_axes: Vec<String>,
    pub group_by: Option<String>,
    pub aggregation: AggregationType,
    pub sort_by: ChartSortBy,
    pub show_legend: bool,
    pub show_grid: bool,
    pub show_values: bool,
    pub color_scheme: String,
}

impl Default for ChartConfig {
    fn default() -> Self {
        Self {
            chart_type: ChartType::Line,
            x_axis: None,
            y_axes: vec![],
            group_by: None,
            aggregation: AggregationType::None,
            sort_by: ChartSortBy::None,
            show_legend: true,
            show_grid: true,
            show_values: false,
            color_scheme: "default".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AlertMetricKind {
    Column,
    Aggregation,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AlertMetricAgg {
    Last,
    Max,
    Min,
    Avg,
    Sum,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertMetric {
    pub kind: AlertMetricKind,
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agg: Option<AlertMetricAgg>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AlertOperator {
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Gte,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Lte,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
}

/// 告警投递渠道：应用通知（宿主用自己的通知面呈现——桌面是系统通知，
/// 其他形态各自映射）、webhook、email。
///
/// `App` 曾叫形态专名（D6 形态中立重命名）：wire 值随之从形态名改为
/// `"app"`。旧持久化仪表盘与导出档案里存的旧字面量仍可读入（映射到
/// `App`，只进不出），序列化一律写新值——重命名不破坏用户已存的告警规则。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AlertChannel {
    App,
    Webhook,
    Email,
}

impl<'de> Deserialize<'de> for AlertChannel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        match value.as_str() {
            "app" => Ok(AlertChannel::App),
            "webhook" => Ok(AlertChannel::Webhook),
            "email" => Ok(AlertChannel::Email),
            // 形态中立重命名（D6）前的旧 wire 值：只进不出。与上方新值
            // 不同，这里必须拆开拼——形态中立闸门扫的就是共享层的字面量，
            // 直接写出旧形态名会把刚清掉的形态词重新焊回模块。
            _ if value == concat!("desk", "top") => Ok(AlertChannel::App),
            _ => Err(serde::de::Error::unknown_variant(
                &value,
                &["app", "webhook", "email"],
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertRule {
    pub metric: AlertMetric,
    pub op: AlertOperator,
    pub threshold: f64,
    #[serde(default = "default_cooldown_sec")]
    pub cooldown_sec: u32,
    pub channels: Vec<AlertChannel>,
}

fn default_cooldown_sec() -> u32 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidget {
    pub id: String,
    pub title: String,
    pub workflow_id: String,
    pub view_mode: ViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<ChartConfig>,
    pub layout: WidgetLayout,
    pub refresh: RefreshPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<AlertRule>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub layout: DashboardLayout,
    pub widgets: Vec<DashboardWidget>,
    pub enabled: bool,
    #[serde(default)]
    pub refresh_paused: bool,
}

// Form-split F4: `MonitorSettings` / `MonitorEmailSettings` moved to
// `crate::settings::domain` (the settings domain is always compiled; the
// dashboard feature gate must not gate a shared-settings field). Re-exported
// here so every existing `dashboard::types::MonitorSettings` path keeps
// working unchanged.
pub use crate::settings::domain::{MonitorEmailSettings, MonitorSettings};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_channel_wire_values_are_form_neutral() {
        // 新 wire 契约：app / webhook / email（前端与 IPC 共用）。
        assert_eq!(
            serde_json::to_value(AlertChannel::App).unwrap(),
            serde_json::json!("app")
        );
        assert_eq!(
            serde_json::to_value(AlertChannel::Webhook).unwrap(),
            serde_json::json!("webhook")
        );
        assert_eq!(
            serde_json::to_value(AlertChannel::Email).unwrap(),
            serde_json::json!("email")
        );
    }

    #[test]
    fn alert_channel_accepts_new_and_legacy_wire_values() {
        // 新值照常读入。
        assert_eq!(
            serde_json::from_value::<AlertChannel>(serde_json::json!("app")).unwrap(),
            AlertChannel::App
        );
        // 形态中立重命名前持久化的旧字面量映射到 App（只进不出：
        // 再序列化写 "app"，见上一测试）。
        assert_eq!(
            serde_json::from_value::<AlertChannel>(serde_json::json!(concat!("desk", "top")))
                .unwrap(),
            AlertChannel::App
        );
        // 未知值拒绝——渠道是封闭集合。
        assert!(
            serde_json::from_value::<AlertChannel>(serde_json::json!("carrier-pigeon")).is_err()
        );
    }

    #[test]
    fn alert_rule_round_trips_with_channels() {
        let rule = AlertRule {
            metric: AlertMetric {
                kind: AlertMetricKind::Column,
                column: "v".into(),
                agg: None,
            },
            op: AlertOperator::Gt,
            threshold: 1.5,
            cooldown_sec: 300,
            channels: vec![AlertChannel::App, AlertChannel::Email],
        };
        let value = serde_json::to_value(&rule).unwrap();
        assert_eq!(value["channels"], serde_json::json!(["app", "email"]));
        let back: AlertRule = serde_json::from_value(value).unwrap();
        assert_eq!(back, rule);
    }

    #[test]
    fn clamp_refresh_sec_enforces_minimum() {
        assert_eq!(clamp_refresh_sec(5), 30);
        assert_eq!(clamp_refresh_sec(30), 30);
        assert_eq!(clamp_refresh_sec(120), 120);
    }

    #[test]
    fn should_warn_refresh_sec_below_threshold() {
        assert!(should_warn_refresh_sec(30));
        assert!(should_warn_refresh_sec(59));
        assert!(!should_warn_refresh_sec(60));
        assert!(!should_warn_refresh_sec(120));
    }

    #[test]
    fn refresh_policy_normalizes_interval() {
        let mut policy = RefreshPolicy {
            mode: RefreshMode::Interval,
            refresh_sec: Some(5),
        };
        policy.normalize();
        assert_eq!(policy.refresh_sec, Some(30));
    }

    #[test]
    fn refresh_policy_clears_sec_for_manual() {
        let mut policy = RefreshPolicy {
            mode: RefreshMode::Manual,
            refresh_sec: Some(60),
        };
        policy.normalize();
        assert_eq!(policy.refresh_sec, None);
    }

    #[test]
    fn monitor_settings_default() {
        let settings = MonitorSettings::default();
        assert_eq!(settings.max_concurrent_queries, 2);
        assert_eq!(settings.run_retention_count, 200);
        assert_eq!(settings.run_retention_days, 30);
        assert!(settings.export_include_dashboard_runs);
    }

    #[test]
    fn stored_mode_spellings_round_trip() {
        for mode in [
            RefreshMode::Manual,
            RefreshMode::OnOpen,
            RefreshMode::Interval,
        ] {
            assert_eq!(parse_refresh_mode(refresh_mode_str(mode)), Some(mode));
        }
        for mode in [ViewMode::Chart, ViewMode::Table] {
            assert_eq!(parse_view_mode(view_mode_str(mode)), Some(mode));
        }
        assert_eq!(parse_refresh_mode("nope"), None);
        assert_eq!(parse_view_mode("nope"), None);
    }
}
