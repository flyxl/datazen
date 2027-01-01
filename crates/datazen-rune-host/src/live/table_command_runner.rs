//! Native table command transport for the resolved inline or pinned session.

use std::sync::{Arc, Mutex};

use datazen::shared::context::RequestContext;
use datazen::shared::error::{ApiError, ApiErrorCode};
use datazen::table_browsing::api::{TargetBinding, TargetCommandRunner};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};

use super::LiveSession;

/// Prefer the already-resolved inline handle for an ordinary typed read.
/// The legacy driver command still uses the runtime artifact shape.
pub(super) struct SessionRunner<'a> {
    pub(super) session: Arc<Mutex<LiveSession>>,
    pub(super) pinned: Option<(Arc<dyn DatabaseDriver>, ConnectionHandle)>,
    pub(super) inline: Option<(&'a dyn DatabaseDriver, &'a ConnectionHandle)>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for SessionRunner<'_> {
    fn inline_table_session(&self) -> Option<(&dyn DatabaseDriver, &ConnectionHandle)> {
        self.inline
    }

    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        command: &str,
        input: serde_json::Value,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        let (driver, handle) = if let Some(binding) = &self.pinned {
            binding.clone()
        } else {
            let session = self.session.lock().map_err(|_| session_closed())?;
            (
                session.driver.clone().ok_or_else(session_closed)?,
                session.handle.clone().ok_or_else(session_closed)?,
            )
        };
        let result = driver
            .execute_command(&handle, command, input)
            .await
            .map_err(|error| ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string()))?;
        let mut output = serde_json::json!({ "kind": "commandResult" });
        output["data"] = result.data;
        Ok(vec![output])
    }
}

fn session_closed() -> ApiError {
    ApiError::new(
        ApiErrorCode::ServiceUnavailable,
        "the live session is not open".to_string(),
    )
}
