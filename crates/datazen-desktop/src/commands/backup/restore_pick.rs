use super::super::CommandError;
use datazen::backup::restore_input::{stage_native_input, StagedRestoreInput};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, Instant},
};

const PICK_TTL: Duration = Duration::from_secs(300);
const MAX_PENDING_PICKS: usize = 16;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreFilePick {
    pick_token: String,
    file_name: String,
}

struct PendingPick {
    token: String,
    session: String,
    database: Option<String>,
    staged: StagedRestoreInput,
    issued_at: Instant,
}

#[derive(Default)]
struct PendingPicks(HashMap<String, PendingPick>);

static PICKS: LazyLock<tokio::sync::Mutex<PendingPicks>> =
    LazyLock::new(|| tokio::sync::Mutex::new(PendingPicks::default()));

impl PendingPicks {
    fn insert(
        &mut self,
        window: String,
        session: String,
        database: Option<String>,
        file_name: String,
        staged: StagedRestoreInput,
    ) -> Result<RestoreFilePick, CommandError> {
        let now = Instant::now();
        self.0
            .retain(|_, pick| now.duration_since(pick.issued_at) < PICK_TTL);
        if self.0.len() >= MAX_PENDING_PICKS && !self.0.contains_key(&window) {
            return Err(CommandError::Validation(
                "Too many pending restore file selections.".into(),
            ));
        }
        let token = uuid::Uuid::new_v4().to_string();
        self.0.insert(
            window,
            PendingPick {
                token: token.clone(),
                session,
                database,
                staged,
                issued_at: now,
            },
        );
        Ok(RestoreFilePick {
            pick_token: token,
            file_name,
        })
    }

    fn take(&mut self, window: &str, token: &str) -> Option<PendingPick> {
        self.0.get(window).filter(|pick| pick.token == token)?;
        self.0
            .remove(window)
            .filter(|pick| pick.issued_at.elapsed() < PICK_TTL)
    }
}

pub(super) async fn prepare(
    window: String,
    session: String,
    database: Option<String>,
    path: PathBuf,
) -> Result<RestoreFilePick, CommandError> {
    let file_name = path
        .file_name()
        .filter(|_| path.is_absolute())
        .ok_or_else(|| CommandError::Validation("The SQL file is unavailable.".into()))?
        .to_string_lossy()
        .into_owned();
    let staged = stage_native_input(&path).await.map_err(|_| {
        CommandError::Validation("Could not read the selected restore input.".into())
    })?;
    let pick = PICKS
        .lock()
        .await
        .insert(window.clone(), session, database, file_name, staged)?;
    let token = pick.pick_token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(PICK_TTL).await;
        discard(&window, &token).await;
    });
    Ok(pick)
}

pub(super) async fn take(
    window: &str,
    token: &str,
    session: &str,
    database: Option<&str>,
) -> Result<StagedRestoreInput, CommandError> {
    PICKS
        .lock()
        .await
        .take(window, token)
        .filter(|pick| pick.session == session && pick.database.as_deref() == database)
        .map(|pick| pick.staged)
        .ok_or_else(|| {
            CommandError::Validation("The selected restore input or target changed.".into())
        })
}

pub(super) async fn discard(window: &str, token: &str) {
    let _ = PICKS.lock().await.take(window, token);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pick_requires_the_original_window_and_target_and_is_consumed_once() {
        let window = uuid::Uuid::new_v4().to_string();
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("input.sql");
        tokio::fs::write(&path, "SELECT 1;").await.unwrap();
        let issue = || {
            prepare(
                window.clone(),
                "session".into(),
                Some("target".into()),
                path.clone(),
            )
        };

        let pick = issue().await.unwrap();
        assert_eq!(pick.file_name, "input.sql");
        assert!(
            take("other-window", &pick.pick_token, "session", Some("target"))
                .await
                .is_err()
        );
        assert!(
            take(&window, &pick.pick_token, "session", Some("other-target"))
                .await
                .is_err()
        );
        assert!(take(&window, &pick.pick_token, "session", Some("target"))
            .await
            .is_err());

        let pick = issue().await.unwrap();
        tokio::fs::remove_file(&path).await.unwrap();
        assert!(take(&window, &pick.pick_token, "session", Some("target"))
            .await
            .is_ok());
        assert!(take(&window, &pick.pick_token, "session", Some("target"))
            .await
            .is_err());

        tokio::fs::write(&path, "SELECT 2;").await.unwrap();
        let pick = issue().await.unwrap();
        discard(&window, &pick.pick_token).await;
        assert!(take(&window, &pick.pick_token, "session", Some("target"))
            .await
            .is_err());
    }
}
