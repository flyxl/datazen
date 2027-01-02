use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    Chart,
    Table,
}

impl ViewMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chart => "chart",
            Self::Table => "table",
        }
    }

    pub fn from_str(value: &str) -> Self {
        parse_view_mode(value).unwrap_or(Self::Chart)
    }
}

pub fn parse_view_mode(value: &str) -> Option<ViewMode> {
    [ViewMode::Chart, ViewMode::Table]
        .into_iter()
        .find(|mode| mode.as_str() == value)
}

pub fn view_mode_str(mode: ViewMode) -> &'static str {
    mode.as_str()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RefreshMode {
    #[default]
    Manual,
    OnOpen,
    Interval,
}

impl RefreshMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::OnOpen => "onOpen",
            Self::Interval => "interval",
        }
    }

    pub fn from_str(value: &str) -> Self {
        parse_refresh_mode(value).unwrap_or_default()
    }
}

pub fn parse_refresh_mode(value: &str) -> Option<RefreshMode> {
    [
        RefreshMode::Manual,
        RefreshMode::OnOpen,
        RefreshMode::Interval,
    ]
    .into_iter()
    .find(|mode| mode.as_str() == value)
}

pub fn refresh_mode_str(mode: RefreshMode) -> &'static str {
    mode.as_str()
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

pub const MIN_REFRESH_SEC: u32 = 30;
pub const REFRESH_WARN_BELOW_SEC: u32 = 60;

pub fn clamp_refresh_sec(n: u32) -> u32 {
    n.max(MIN_REFRESH_SEC)
}

impl RefreshPolicy {
    pub fn normalize(&mut self) {
        self.refresh_sec = self.interval_secs();
    }

    pub fn interval_secs(&self) -> Option<u32> {
        match self.mode {
            RefreshMode::Interval => Some(clamp_refresh_sec(
                self.refresh_sec.unwrap_or(MIN_REFRESH_SEC),
            )),
            _ => None,
        }
    }
}
