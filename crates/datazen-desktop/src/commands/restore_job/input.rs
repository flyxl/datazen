//! Desktop error mapping for the shared restore input staging use case.
use super::{storage_error, CommandError};
use datazen::backup::restore_input::{self, RestoreInputError, StagedRestoreInput};
use datazen::{
    execution::{domain::ArtifactRepository, target::ExecutionTarget},
    restore_job::RestorePlan,
    RequestContext,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) enum RestoreSource {
    Path(PathBuf),
    Staged(StagedRestoreInput),
}

pub(super) async fn upload_native_input(
    context: &RequestContext,
    artifacts: Arc<dyn ArtifactRepository>,
    target: ExecutionTarget,
    config_revision: u64,
    path: &Path,
    options: &[String],
) -> Result<RestorePlan, CommandError> {
    restore_input::upload_native_input(context, artifacts, target, config_revision, path, options)
        .await
        .map_err(map_restore_input_error)
}

pub(super) async fn upload(
    context: &RequestContext,
    artifacts: Arc<dyn ArtifactRepository>,
    target: ExecutionTarget,
    config_revision: u64,
    source: RestoreSource,
    options: &[String],
) -> Result<RestorePlan, CommandError> {
    match source {
        RestoreSource::Path(path) => {
            upload_native_input(context, artifacts, target, config_revision, &path, options).await
        }
        RestoreSource::Staged(staged) => restore_input::upload_staged_input(
            context,
            artifacts,
            target,
            config_revision,
            &staged,
            options,
        )
        .await
        .map_err(map_restore_input_error),
    }
}

fn map_restore_input_error(error: RestoreInputError) -> CommandError {
    match error {
        RestoreInputError::Io(error) => CommandError::Io(error),
        RestoreInputError::Empty => CommandError::Validation("Restore input is empty".into()),
        RestoreInputError::Storage(source) => storage_error(source),
    }
}
