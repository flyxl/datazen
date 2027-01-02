use super::AlertOperator;
use serde::{Deserialize, Serialize};

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ViewMode {
        Chart => "chart",
        Table => "table",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum RefreshMode {
        Manual => "manual",
        OnOpen => "onOpen",
        Interval => "interval",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshPolicy {
    pub mode: RefreshMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_sec: Option<u32>,
}

pub const DEFAULT_REFRESH: RefreshPolicy = RefreshPolicy {
    mode: RefreshMode::Manual,
    refresh_sec: None,
};

impl Default for RefreshPolicy {
    fn default() -> Self {
        DEFAULT_REFRESH
    }
}

impl AlertOperator {
    pub const ALL: [Self; 6] = [Self::Gt, Self::Gte, Self::Lt, Self::Lte, Self::Eq, Self::Ne];

    pub fn from_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|op| op.as_str() == value)
            .unwrap_or(Self::Gt)
    }
}

impl ViewMode {
    pub fn from_str(value: &str) -> Self {
        if value == Self::Table.as_str() {
            Self::Table
        } else {
            Self::Chart
        }
    }
}

impl Default for RefreshMode {
    fn default() -> Self {
        DEFAULT_REFRESH.mode
    }
}

impl RefreshMode {
    pub fn from_str(value: &str) -> Self {
        [Self::OnOpen, Self::Interval]
            .into_iter()
            .find(|mode| mode.as_str() == value)
            .unwrap_or_default()
    }
}

pub const MIN_REFRESH_SEC: u32 = 30;

pub const REFRESH_WARN_BELOW_SEC: u32 = 60;

pub fn clamp_refresh_sec(n: u32) -> u32 {
    n.max(MIN_REFRESH_SEC)
}

pub fn normalize_refresh_policy(refresh: RefreshPolicy) -> RefreshPolicy {
    if refresh.mode == RefreshMode::Interval {
        RefreshPolicy {
            mode: RefreshMode::Interval,
            refresh_sec: Some(clamp_refresh_sec(
                refresh.refresh_sec.unwrap_or(MIN_REFRESH_SEC),
            )),
        }
    } else {
        RefreshPolicy {
            mode: refresh.mode,
            refresh_sec: None,
        }
    }
}

pub fn should_warn_refresh_sec(refresh: RefreshPolicy) -> bool {
    refresh.mode == RefreshMode::Interval
        && refresh
            .refresh_sec
            .is_some_and(|sec| sec < REFRESH_WARN_BELOW_SEC)
}

#[cfg(test)]
mod tests;
