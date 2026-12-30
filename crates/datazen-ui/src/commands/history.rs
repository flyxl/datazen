//! Scope used by the history retention controls.
use serde::{Deserialize, Serialize};

/// `HistoryPurgeScope`: which history a purge touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryPurgeScope {
    Query,
    Workflow,
    All,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn the_purge_scope_vocabulary_is_the_lowercase_wire() {
        assert_eq!(
            serde_json::to_value(HistoryPurgeScope::Query).unwrap_or_default(),
            json!("query")
        );
        assert_eq!(
            serde_json::to_value(HistoryPurgeScope::Workflow).unwrap_or_default(),
            json!("workflow")
        );
        assert_eq!(
            serde_json::to_value(HistoryPurgeScope::All).unwrap_or_default(),
            json!("all")
        );
    }
}
