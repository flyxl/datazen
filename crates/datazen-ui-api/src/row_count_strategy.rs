use crate::types::{CountStrategy, RowCountMode};

/// The evidence behind the row count of an interactive table read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTableRowCount {
    Exact(u64),
    Estimated(u64),
    Unknown,
}

impl NativeTableRowCount {
    /// Interpret fresh count metadata for the common grid. A missing kind can
    /// be a legacy response or mean “reuse”; it does not prove a fresh count.
    pub fn from_reported(total: Option<i64>, kind: Option<CountStrategy>) -> Self {
        match (kind, total.and_then(|total| u64::try_from(total).ok())) {
            (Some(CountStrategy::Exact), Some(total)) => Self::Exact(total),
            (Some(CountStrategy::Estimated), Some(total)) => Self::Estimated(total),
            _ => Self::Unknown,
        }
    }
}

pub struct CountStrategyInput {
    pub mode: RowCountMode,
    pub threshold: f64,
    pub known_row_count: Option<f64>,
}

pub fn resolve_count_strategy(input: &CountStrategyInput) -> Option<CountStrategy> {
    match input.mode {
        RowCountMode::None => Some(CountStrategy::Unsupported),
        RowCountMode::Exact => Some(CountStrategy::Exact),
        RowCountMode::Estimated => Some(CountStrategy::Estimated),
        RowCountMode::Auto => {
            let Some(known) = input.known_row_count else {
                return None;
            };
            if !known.is_finite() {
                return None;
            }
            if !input.threshold.is_finite() || input.threshold <= 0.0 {
                return Some(CountStrategy::Exact);
            }
            if known > input.threshold {
                Some(CountStrategy::Estimated)
            } else {
                Some(CountStrategy::Exact)
            }
        }
    }
}

#[cfg(test)]
mod tests;
