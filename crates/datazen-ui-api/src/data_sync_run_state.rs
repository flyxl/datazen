use serde_json::Value;

pub const DATA_SYNC_RUN_STATE_GAP: [&str; 3] = [
    "React useState / Dispatch runtime",
    "the hook subscription that re-renders a consumer on a set",
    "SetStateAction updater closures evaluated by React",
];

pub const DATA_SYNC_RUN_STATE_SURFACE: [&str; 6] = [
    "DataSyncRunState",
    "writeOutcomeUncertain",
    "scopeReconfirmationRequired",
    "lastExecutionResult",
    "useDataSyncRunState",
    "DATA_SYNC_RUN_STATE_GAP",
];

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DataSyncExecutionOutcome {
        NotStarted => "not_started",
        Committed => "committed",
        PartiallyApplied => "partially_applied",
        RolledBack => "rolled_back",
        Unknown => "unknown",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataSyncConflict {
    pub table: String,
    pub operation: String,
    pub row_key: Vec<Value>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataSyncExecutionResult {
    pub applied: u64,
    pub rolled_back: bool,
    pub rollback_reason: Option<String>,
    pub affected_rows: Option<u64>,
    pub skipped: Option<u64>,
    pub conflicts: Vec<DataSyncConflict>,
    pub outcome: DataSyncExecutionOutcome,
    pub error: Option<String>,
}

pub enum SetAction<T> {
    Value(T),
    Update(Box<dyn FnOnce(T) -> T>),
}

impl<T> SetAction<T> {
    pub fn apply(self, current: T) -> T {
        match self {
            Self::Value(value) => value,
            Self::Update(update) => update(current),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataSyncRunState {
    pub write_outcome_uncertain: bool,
    pub scope_reconfirmation_required: bool,
    pub last_execution_result: Option<DataSyncExecutionResult>,
}

impl DataSyncRunState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_write_outcome_uncertain(&mut self, action: SetAction<bool>) {
        self.write_outcome_uncertain = action.apply(self.write_outcome_uncertain);
    }

    pub fn set_scope_reconfirmation_required(&mut self, action: SetAction<bool>) {
        self.scope_reconfirmation_required = action.apply(self.scope_reconfirmation_required);
    }

    pub fn set_last_execution_result(
        &mut self,
        action: SetAction<Option<DataSyncExecutionResult>>,
    ) {
        self.last_execution_result = action.apply(self.last_execution_result.clone());
    }
}

#[cfg(test)]
mod tests;
