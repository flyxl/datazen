//! Ordered migration counters. Consumers choose how to interpret absent and invalid values.

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Progress<T> {
        pub read: Option<T>,
        pub converted: Option<T>,
        pub attempted: Option<T>,
        pub committed: Option<T>,
        pub unknown: Option<T>,
    }
}

impl<T> Progress<T> {
    pub(crate) fn counts(&self, read: impl Fn(&Option<T>) -> u64) -> String {
        [
            &self.read,
            &self.converted,
            &self.attempted,
            &self.committed,
            &self.unknown,
        ]
        .map(|bucket| read(bucket).to_string())
        .join(" / ")
    }
}

/// Callers trim according to the rules of their respective input formats.
pub(crate) fn decimal(text: &str) -> Option<u64> {
    const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<u64>().ok()?;
    (value <= MAX_SAFE_INTEGER).then_some(value)
}
