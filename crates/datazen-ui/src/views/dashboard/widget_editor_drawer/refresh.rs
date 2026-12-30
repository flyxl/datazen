//! The drawer owns refresh presets and interval input. Policy defaults,
//! validation and warnings come from the shared dashboard contract.

use crate::views::dashboard::dashboard_panel::{RefreshModeVm, RefreshPolicyVm};
pub use dashboard_types::{clamp_refresh_sec, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC};
use datazen_ui_api::dashboard_types;

pub fn normalize_refresh_policy(refresh: &RefreshPolicyVm) -> RefreshPolicyVm {
    dashboard_types::normalize_refresh_policy(*refresh)
}

pub fn should_warn_refresh_sec(refresh: &RefreshPolicyVm) -> bool {
    dashboard_types::should_warn_refresh_sec(*refresh)
}

/// React's `RefreshPreset` — the preset vocabulary the refresh select shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshPreset {
    Manual,
    OnOpen,
    Daily,
    Hourly,
    Custom,
}

impl RefreshPreset {
    crate::ui::choice_labels! {
        /// The select's option value (React's wire spelling).
        pub fn as_str;
        /// The option's label key.
        pub fn label_key;
        {
            Manual => ("manual", "dashboard.refreshMode.manual"),
            OnOpen => ("onOpen", "dashboard.refreshMode.onOpen"),
            Daily => ("daily", "dashboard.refreshPreset.daily"),
            Hourly => ("hourly", "dashboard.refreshPreset.hourly"),
            Custom => ("custom", "dashboard.refreshPreset.custom"),
        }
        /// The select's option order (React's inline options array).
        pub const ALL: [Self; 5];
    }

    /// Parse the select's value; unknown values fall back to `custom` (the
    /// select never offers one).
    pub fn from_str(value: &str) -> Self {
        match value {
            "manual" => Self::Manual,
            "onOpen" => Self::OnOpen,
            "daily" => Self::Daily,
            "hourly" => Self::Hourly,
            _ => Self::Custom,
        }
    }
}

/// React's `refreshPolicyToPreset`.
pub fn refresh_policy_to_preset(mode: RefreshModeVm, sec: Option<u32>) -> RefreshPreset {
    match mode {
        RefreshModeVm::Manual => RefreshPreset::Manual,
        RefreshModeVm::OnOpen => RefreshPreset::OnOpen,
        RefreshModeVm::Interval => match sec {
            Some(86400) => RefreshPreset::Daily,
            Some(3600) => RefreshPreset::Hourly,
            _ => RefreshPreset::Custom,
        },
    }
}

/// React's `IntervalUnit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntervalUnit {
    Days,
    Hours,
    Minutes,
    Seconds,
}

impl IntervalUnit {
    crate::ui::choice_labels! {
        pub fn as_str;
        /// The option's label key.
        pub fn label_key;
        {
            Days => ("days", "dashboard.intervalUnit.days"),
            Hours => ("hours", "dashboard.intervalUnit.hours"),
            Minutes => ("minutes", "dashboard.intervalUnit.minutes"),
            Seconds => ("seconds", "dashboard.intervalUnit.seconds"),
        }
        /// The select's option order (React's inline options array).
        pub const ALL: [Self; 4];
    }

    /// Parse the select's value; unknown values fall back to `seconds`.
    pub fn from_str(value: &str) -> Self {
        match value {
            "days" => Self::Days,
            "hours" => Self::Hours,
            "minutes" => Self::Minutes,
            _ => Self::Seconds,
        }
    }

    /// React's `INTERVAL_MULTIPLIERS`.
    pub fn multiplier(self) -> u32 {
        match self {
            Self::Days => 86400,
            Self::Hours => 3600,
            Self::Minutes => 60,
            Self::Seconds => 1,
        }
    }
}

/// React's `secToUnitAndValue`: the largest unit that divides the interval
/// exactly (days → hours → minutes), else seconds.
pub fn sec_to_unit_and_value(sec: u32) -> (IntervalUnit, u32) {
    if sec >= 86400 && sec % 86400 == 0 {
        (IntervalUnit::Days, sec / 86400)
    } else if sec >= 3600 && sec % 3600 == 0 {
        (IntervalUnit::Hours, sec / 3600)
    } else if sec >= 60 && sec % 60 == 0 {
        (IntervalUnit::Minutes, sec / 60)
    } else {
        (IntervalUnit::Seconds, sec)
    }
}

/// JS `Number(text)`: `None` for text that does not parse (JS's `NaN`);
/// empty and blank text are JS's `0`.
pub fn js_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed.parse::<f64>().ok()
}

/// React's interval parse: `Math.max(1, Number(v) || 1)` — `0` and `NaN`
/// both fall to `1`.
pub fn js_number_or_one(text: &str) -> f64 {
    let n = js_number(text).unwrap_or(0.0);
    let n = if n == 0.0 { 1.0 } else { n };
    n.max(1.0)
}
