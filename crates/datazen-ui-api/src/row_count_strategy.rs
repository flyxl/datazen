use crate::types::{CountStrategy, RowCountMode};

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
