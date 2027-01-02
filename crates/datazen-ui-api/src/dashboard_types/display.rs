use super::AlertOperator;
pub use datazen_domain_contracts::dashboard::{
    clamp_refresh_sec, RefreshMode, RefreshPolicy, ViewMode, DEFAULT_REFRESH, MIN_REFRESH_SEC,
    REFRESH_WARN_BELOW_SEC,
};

impl AlertOperator {
    pub const ALL: [Self; 6] = [Self::Gt, Self::Gte, Self::Lt, Self::Lte, Self::Eq, Self::Ne];

    pub fn from_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|op| op.as_str() == value)
            .unwrap_or(Self::Gt)
    }
}

pub fn normalize_refresh_policy(mut refresh: RefreshPolicy) -> RefreshPolicy {
    refresh.normalize();
    refresh
}

pub fn should_warn_refresh_sec(refresh: RefreshPolicy) -> bool {
    refresh.mode == RefreshMode::Interval
        && refresh
            .refresh_sec
            .is_some_and(|sec| sec < REFRESH_WARN_BELOW_SEC)
}

#[cfg(test)]
mod tests;
