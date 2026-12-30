//! Widget display and refresh settings shared by the dashboard and its editor.
use super::{AlertOperator, WidgetRunStatus};
use serde::{Deserialize, Serialize};

wire_enum! {
    /// React `ViewMode = 'chart' | 'table'` — how a widget renders its run
    /// results.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ViewMode {
        Chart => "chart",
        Table => "table",
    }
}

wire_enum! {
    /// React `RefreshMode = 'manual' | 'onOpen' | 'interval'` — when a
    /// dashboard refreshes its widgets.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum RefreshMode {
        Manual => "manual",
        OnOpen => "onOpen",
        Interval => "interval",
    }
}

/// React `RefreshPolicy = { mode: RefreshMode; refreshSec?: number }` —
/// one dashboard's refresh posture. `refreshSec` is present (and
/// clamped) only for `interval`; absent stays absent. Thin mirror of the
/// native twin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshPolicy {
    pub mode: RefreshMode,
    /// Present only for `interval` (clamped server-side to
    /// [`MIN_REFRESH_SEC`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_sec: Option<u32>,
}

/// React `DEFAULT_REFRESH = { mode: 'manual' }` — the literal object:
/// enum-plus-`Option`, const-able, and the exact wire is `{"mode":
/// "manual"}` with no `refreshSec` key.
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
    /// Comparison options in the dashboard editor's display order.
    pub const ALL: [Self; 6] = [Self::Gt, Self::Gte, Self::Lt, Self::Lte, Self::Eq, Self::Ne];

    pub fn from_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|op| op.as_str() == value)
            .unwrap_or(Self::Gt)
    }
}

impl WidgetRunStatus {
    /// Unknown status text must never be presented as a successful run.
    pub fn from_str(value: &str) -> Self {
        [Self::Ok, Self::Timeout]
            .into_iter()
            .find(|status| status.as_str() == value)
            .unwrap_or(Self::Error)
    }
}

impl ViewMode {
    /// Picker fallback only. Stored values still require an exact match.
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
    /// A missing or unknown picker value cannot enable automatic refresh.
    pub fn from_str(value: &str) -> Self {
        [Self::OnOpen, Self::Interval]
            .into_iter()
            .find(|mode| mode.as_str() == value)
            .unwrap_or_default()
    }
}

/// React `MIN_REFRESH_SEC = 30` — the smallest interval refresh the
/// product will run (clamped server-side too; the native twin carries its
/// own copy for the scheduler).
pub const MIN_REFRESH_SEC: u32 = 30;

/// React `REFRESH_WARN_BELOW_SEC = 60` — an interval denser than this
/// draws the non-blocking UI warning ([`should_warn_refresh_sec`]).
pub const REFRESH_WARN_BELOW_SEC: u32 = 60;

/// React `clampRefreshSec` — floor an interval refresh at
/// [`MIN_REFRESH_SEC`] (seconds are small non-negative ints; the native
/// twin's `u32` width).
pub fn clamp_refresh_sec(n: u32) -> u32 {
    n.max(MIN_REFRESH_SEC)
}

/// React `normalizeRefreshPolicy` — the facade's write-side normalization:
/// an `interval` policy gets its seconds clamped (defaulting an absent
/// leg to [`MIN_REFRESH_SEC`], the `??` in the React source), and every
/// non-interval policy **drops** its seconds leg — React's non-interval
/// branch returns `{ mode }` only.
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

/// React `shouldWarnRefreshSec` — the non-blocking warning's predicate:
/// true only for an `interval` policy whose seconds are present and below
/// [`REFRESH_WARN_BELOW_SEC`].
pub fn should_warn_refresh_sec(refresh: RefreshPolicy) -> bool {
    refresh.mode == RefreshMode::Interval
        && refresh
            .refresh_sec
            .is_some_and(|sec| sec < REFRESH_WARN_BELOW_SEC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_fallbacks_do_not_relax_persisted_values() {
        for mode in [
            RefreshMode::Manual,
            RefreshMode::OnOpen,
            RefreshMode::Interval,
        ] {
            assert_eq!(RefreshMode::from_str(mode.as_str()), mode);
        }
        for mode in [ViewMode::Chart, ViewMode::Table] {
            assert_eq!(ViewMode::from_str(mode.as_str()), mode);
        }
        assert_eq!(RefreshPolicy::default(), DEFAULT_REFRESH);
        assert_eq!(RefreshMode::default(), RefreshMode::Manual);
        assert_eq!(RefreshMode::from_str("onopen"), RefreshMode::Manual);
        assert_eq!(ViewMode::from_str("TABLE"), ViewMode::Chart);
        assert!(serde_json::from_str::<RefreshMode>(r#""onopen""#).is_err());
        assert!(serde_json::from_str::<ViewMode>(r#""TABLE""#).is_err());
    }
}
