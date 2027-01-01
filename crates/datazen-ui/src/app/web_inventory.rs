//! Request coalescing for one browser-owned connection inventory.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum InventoryRequest {
    #[default]
    Idle,
    Loading,
    RefreshAgain,
}

impl InventoryRequest {
    /// Ordinary mounts coalesce. A later explicit refresh supersedes one
    /// pending snapshot; repeated refreshes reserve at most one follow-up.
    pub(super) fn begin(&mut self, refresh: bool) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Loading;
                true
            }
            _ if refresh => {
                *self = Self::RefreshAgain;
                false
            }
            _ => false,
        }
    }

    /// Return whether the old result should be discarded and a fresh read
    /// started. No retry follows completion without an explicit request.
    pub(super) fn finish(&mut self) -> bool {
        std::mem::take(self) == Self::RefreshAgain
    }
}

/// Creation capabilities are independent of the readable connection inventory.
/// A result can only publish into the particular modal that asked for it.
pub(super) mod creation_catalog;

fn decode_workflow_rows<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    message: &str,
    id: impl for<'a> Fn(&'a T) -> Option<&'a str>,
) -> Result<Vec<T>, String> {
    let rows: Vec<T> = serde_json::from_slice(bytes).map_err(|_| message.to_owned())?;
    let mut ids = std::collections::BTreeSet::new();
    if rows.iter().any(|row| !id(row).is_some_and(|id| !id.is_empty() && ids.insert(id))) {
        return Err(message.to_owned());
    }
    Ok(rows)
}

pub(super) fn decode_workflow_inventory(bytes: &[u8]) -> Result<Vec<datazen_ui_api::WorkflowListItem>, String> {
    decode_workflow_rows(bytes, "The server returned an invalid workflow inventory.",
        |row: &datazen_ui_api::WorkflowListItem| Some(row.id.as_str()))
}

pub(super) fn decode_workflow_history(bytes: &[u8]) -> Result<Vec<datazen_ui_api::WorkflowRunListItem>, String> {
    decode_workflow_rows(bytes, "The server returned an invalid workflow history.",
        |row: &datazen_ui_api::WorkflowRunListItem| (!row.workflow_id.is_empty()).then_some(row.id.as_str()))
}

pub(super) fn decode_workflow_report(bytes: &[u8]) -> Result<std::sync::Arc<datazen_ui_api::WorkflowExecutionResult>, String> {
    serde_json::from_slice(bytes).map_err(|_| "The server returned an invalid workflow report.".into())
}

#[cfg(test)]
mod tests;
