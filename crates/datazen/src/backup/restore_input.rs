//! Native-selected file staging and owner-bound restore Artifact upload.
use super::RestorePlan;
use crate::{
    execution::domain::{ArtifactRepository, ArtifactSpec, ChunkPayload},
    execution::target::ExecutionTarget,
    execution::AbortReason,
    shared::id::{Counter, ExecutionId},
    RequestContext,
};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};
use tokio::io::AsyncReadExt;

#[derive(Debug, thiserror::Error)]
pub enum RestoreInputError {
    #[error("Could not read the selected restore input")]
    Io(#[from] std::io::Error),
    #[error("Restore input is empty")]
    Empty,
    #[error("Restore artifact storage is unavailable")]
    Storage(crate::PortError),
}

/// Private copy of the bytes chosen through a host file picker.
pub struct StagedRestoreInput {
    directory: tempfile::TempDir,
}

impl StagedRestoreInput {
    fn path(&self) -> std::path::PathBuf {
        self.directory.path().join("restore-input.sql")
    }
}

pub async fn stage_native_input(path: &Path) -> Result<StagedRestoreInput, RestoreInputError> {
    let staged = StagedRestoreInput {
        directory: tempfile::tempdir()?,
    };
    tokio::fs::copy(path, staged.path()).await?;
    Ok(staged)
}

/// Stage a file selected by the host and bind the resulting artifact to the
/// target and caller. The source path stays outside the job payload.
pub async fn upload_native_input(
    context: &RequestContext,
    artifacts: Arc<dyn ArtifactRepository>,
    target: ExecutionTarget,
    config_revision: u64,
    path: &Path,
    options: &[String],
) -> Result<RestorePlan, RestoreInputError> {
    let staged = stage_native_input(path).await?;
    upload_staged_input(
        context,
        artifacts,
        target,
        config_revision,
        &staged,
        options,
    )
    .await
}

pub async fn upload_staged_input(
    context: &RequestContext,
    artifacts: Arc<dyn ArtifactRepository>,
    target: ExecutionTarget,
    config_revision: u64,
    staged: &StagedRestoreInput,
    options: &[String],
) -> Result<RestorePlan, RestoreInputError> {
    let mut file = tokio::fs::File::open(staged.path()).await?;
    let (artifact, mut writer) = artifacts
        .create(
            context,
            ArtifactSpec::new(
                context.organization_id.clone(),
                context.principal_id.clone(),
                ExecutionId::new(uuid::Uuid::new_v4().to_string()),
                RestorePlan::target_fingerprint(&target),
            ),
        )
        .await
        .map_err(RestoreInputError::Storage)?;
    let mut hash = Sha256::new();
    let upload = async {
        let mut buffer = vec![0; 64 * 1024];
        let mut bytes = 0u64;
        loop {
            let count = file.read(&mut buffer).await?;
            if count == 0 {
                break;
            }
            bytes += count as u64;
            hash.update(&buffer[..count]);
            artifacts
                .append_chunk(&mut writer, ChunkPayload::new(buffer[..count].to_vec()))
                .await
                .map_err(RestoreInputError::Storage)?;
        }
        if bytes == 0 {
            return Err(RestoreInputError::Empty);
        }
        Ok::<u64, RestoreInputError>(bytes)
    }
    .await;
    let bytes = match upload {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = artifacts.abort(writer, AbortReason::ExecutionFailed).await;
            return Err(error);
        }
    };
    artifacts
        .finalize(writer)
        .await
        .map_err(RestoreInputError::Storage)?;
    let parsed = super::parse_restore_options(options);
    Ok(RestorePlan {
        plan_id: uuid::Uuid::new_v4().to_string(),
        target,
        config_revision: Counter::new(config_revision),
        artifact_id: artifact,
        input_sha256: format!("{:x}", hash.finalize()),
        input_bytes: Counter::new(bytes),
        single_transaction: parsed.single_transaction,
        overwrite: parsed.overwrite,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        execution::{runtime::artifact::FileArtifactRepository, target::NamespaceTarget},
        shared::id::{ClientInstanceId, ConnectionId, OrganizationId, PrincipalId, RequestId},
    };

    #[tokio::test]
    async fn stages_selected_bytes_and_refuses_empty_input() {
        let root = tempfile::tempdir().unwrap();
        let artifacts =
            Arc::new(FileArtifactRepository::open(root.path().join("artifacts")).unwrap());
        let context = RequestContext::new(
            OrganizationId::new("test-org"),
            PrincipalId::new("test-user"),
            None,
            ClientInstanceId::new("test-client"),
            RequestId::new("test-request"),
            None,
        );
        let target = ExecutionTarget::new(
            ConnectionId::new("test-connection"),
            NamespaceTarget::new(Some("test-db".into()), None, None, vec![]),
        );
        let path = root.path().join("selected.sql");
        let sql = b"SELECT 1;\n";
        std::fs::write(&path, sql).unwrap();
        let staged = stage_native_input(&path).await.unwrap();
        std::fs::write(&path, b"SELECT 2;\n").unwrap();
        let plan = upload_staged_input(
            &context,
            artifacts.clone(),
            target.clone(),
            7,
            &staged,
            &["single-transaction".into()],
        )
        .await
        .unwrap();
        assert_eq!(plan.config_revision, Counter::new(7));
        assert_eq!(plan.input_bytes, Counter::new(sql.len() as u64));
        assert_eq!(plan.input_sha256, format!("{:x}", Sha256::digest(sql)));
        assert!(plan.single_transaction);
        assert!(!plan.overwrite);

        std::fs::write(&path, []).unwrap();
        assert!(matches!(
            upload_native_input(&context, artifacts, target, 7, &path, &[]).await,
            Err(RestoreInputError::Empty)
        ));
    }
}
