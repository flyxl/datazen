//! Exact ordered migration counters. A missing receipt bucket is not zero.

use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub read: Option<u64>,
    pub converted: Option<u64>,
    pub attempted: Option<u64>,
    pub committed: Option<u64>,
    pub unknown: Option<u64>,
}

/// Format only at the display boundary; unknown never becomes a fabricated count.
pub(crate) struct CounterLabel(pub Option<u64>);

impl fmt::Display for CounterLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(value) => fmt::Display::fmt(&value, f),
            None => f.write_str("—"),
        }
    }
}

impl Progress {
    pub fn counts(&self) -> String {
        format!(
            "{} / {} / {} / {} / {}",
            CounterLabel(self.read),
            CounterLabel(self.converted),
            CounterLabel(self.attempted),
            CounterLabel(self.committed),
            CounterLabel(self.unknown),
        )
    }
}

impl From<&datazen_ui_api::native_database_transfer::TransferProgress> for Progress {
    fn from(progress: &datazen_ui_api::native_database_transfer::TransferProgress) -> Self {
        Self {
            read: Some(progress.read),
            converted: Some(progress.converted),
            attempted: Some(progress.attempted),
            committed: Some(progress.committed),
            unknown: Some(progress.unknown),
        }
    }
}
