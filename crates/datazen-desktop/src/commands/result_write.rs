//! Bind the shared result edit to Desktop's runtime and connection profile.
use super::{AppState, CommandError};
use crate::platform::into_command_error;
use datazen::application::sessions::ConnectionUseCases;
use datazen::execution::application::RuntimeConnectionUseCases;
use datazen::shared::{
    context::RequestContext,
    error::ApiError,
    id::{ArtifactId, Counter},
};
use datazen::table_editing::{
    result_write::{self, ResultWriteContext, ResultWriteError},
    ArtifactChunkReader,
};

pub use result_write::ResultCellWrite;

struct ArtifactReader(RuntimeConnectionUseCases);

#[async_trait::async_trait]
impl ArtifactChunkReader for ArtifactReader {
    async fn read_chunk(
        &self,
        context: &RequestContext,
        id: &ArtifactId,
        index: Counter,
    ) -> Result<datazen::execution::ResultChunk, ApiError> {
        self.0.read_artifact_chunk(context, id.clone(), index).await
    }
}

pub(crate) async fn commit_query_result_cell(
    state: &AppState,
    request: ResultCellWrite,
) -> Result<(), CommandError> {
    let adapter = state.platform_require().map_err(into_command_error)?;
    let context = adapter.begin_call().context().clone();
    let runtime = adapter.runtime().map_err(into_command_error)?;
    let session = runtime
        .get_session(&context, request.binding.handle.clone())
        .await
        .map_err(into_command_error)?;
    let (config, profile) = state
        .store
        .platform_profile(session.connection_id.as_str())
        .await
        .ok_or_else(|| CommandError::NotFound("Connection profile unavailable".into()))?;
    if !profile.enabled {
        return Err(CommandError::Validation(
            "Result connection configuration changed".into(),
        ));
    }
    let driver = state
        .driver_registry
        .get_sql_driver_by_name(config.database_type.as_str())
        .await
        .ok_or_else(|| CommandError::NotConfigured("SQL driver unavailable".into()))?;
    let artifacts = ArtifactReader(runtime.as_ref().clone());
    result_write::commit_query_result_cell(
        ResultWriteContext {
            runtime: runtime.as_ref(),
            artifacts: &artifacts,
            request: &context,
            driver: driver.as_ref(),
            connection_id: session.connection_id.as_str(),
            config_revision: Counter::new(profile.config_revision),
            read_only: config.read_only,
        },
        request,
    )
    .await
    .map_err(|error| match error {
        ResultWriteError::Validation(message) => CommandError::Validation(message),
        ResultWriteError::Driver(error) => CommandError::Driver(error),
        ResultWriteError::Runtime(error) => into_command_error(error),
        ResultWriteError::Plan(error) => CommandError::from(error),
    })
}
