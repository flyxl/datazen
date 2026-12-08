//! Durable grants and accepted occurrences. A crash leaves an accepted job
//! without a confirmed result; it is never replayed.
use datazen::dashboard::domain::types::WidgetRun;
use datazen::monitor::domain::MonitorGrant;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Approval {
    pub grant: MonitorGrant,
    pub profile_binding: String,
    pub widget_created_at: String,
}

pub(super) struct Store(Mutex<Connection>);
pub(super) type Result<T> = std::result::Result<T, &'static str>;

const UNAVAILABLE: &str = "The monitor store is unavailable.";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
            {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(UNAVAILABLE),
            }
        }
        if std::fs::symlink_metadata(path)
            .is_ok_and(|entry| !entry.is_file() || entry.file_type().is_symlink())
        {
            return Err(UNAVAILABLE);
        }
        let db = Connection::open(path).map_err(|_| UNAVAILABLE)?;
        db.busy_timeout(std::time::Duration::from_millis(200))
            .map_err(|_| UNAVAILABLE)?;
        db.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS grants (
                board TEXT NOT NULL, widget TEXT NOT NULL, id TEXT NOT NULL UNIQUE,
                approval TEXT NOT NULL, PRIMARY KEY(board, widget)
            );
            CREATE TABLE IF NOT EXISTS occurrences (
                id TEXT PRIMARY KEY, board TEXT NOT NULL, widget TEXT NOT NULL,
                workflow TEXT NOT NULL, incarnation TEXT NOT NULL, grant_id TEXT NOT NULL,
                accepted INTEGER NOT NULL, dispatched INTEGER NOT NULL, result TEXT
            );
            CREATE INDEX IF NOT EXISTS monitor_results
                ON occurrences(board, widget, workflow, incarnation, accepted);
        ",
        )
        .map_err(|_| UNAVAILABLE)?;
        Ok(Self(Mutex::new(db)))
    }

    pub fn get(&self, board: &str, widget: &str) -> Result<Option<Approval>> {
        let db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        approval(&db, board, widget)
    }

    pub fn by_id(&self, id: &str) -> Result<Option<Approval>> {
        let db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let json: Option<String> = db
            .query_row("SELECT approval FROM grants WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| UNAVAILABLE)?;
        json.map(|json| serde_json::from_str(&json).map_err(|_| UNAVAILABLE))
            .transpose()
    }

    pub fn authorize(&self, mut next: Approval) -> Result<Approval> {
        let mut db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| UNAVAILABLE)?;
        let grant = &mut next.grant;
        if let Some(previous) = approval(&tx, &grant.dashboard_id, &grant.widget_id)? {
            grant.revocation_version = previous
                .grant
                .revocation_version
                .checked_add(1)
                .ok_or(UNAVAILABLE)?;
        }
        let json = serde_json::to_string(&next).map_err(|_| UNAVAILABLE)?;
        tx.execute(
            "INSERT INTO grants(board,widget,id,approval) VALUES (?1,?2,?3,?4)
            ON CONFLICT(board,widget) DO UPDATE SET id=excluded.id,approval=excluded.approval",
            params![
                next.grant.dashboard_id,
                next.grant.widget_id,
                next.grant.id,
                json
            ],
        )
        .map_err(|_| UNAVAILABLE)?;
        tx.commit().map_err(|_| UNAVAILABLE)?;
        Ok(next)
    }

    pub fn revoke(&self, board: &str, widget: &str) -> Result<()> {
        let mut db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| UNAVAILABLE)?;
        if let Some(mut previous) = approval(&tx, board, widget)? {
            previous.grant.revoked = true;
            let json = serde_json::to_string(&previous).map_err(|_| UNAVAILABLE)?;
            tx.execute(
                "UPDATE grants SET approval=?3 WHERE board=?1 AND widget=?2",
                params![board, widget, json],
            )
            .map_err(|_| UNAVAILABLE)?;
        }
        tx.commit().map_err(|_| UNAVAILABLE)
    }

    pub fn claim(
        &self,
        id: &str,
        expected: &Approval,
        scheduled: i64,
        now: i64,
        interval: i64,
    ) -> Result<bool> {
        let grant = &expected.grant;
        let mut db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| UNAVAILABLE)?;
        if approval(&tx, &grant.dashboard_id, &grant.widget_id)?.as_ref() != Some(expected) {
            return Ok(false);
        }
        let accepted = tx.execute(
            "INSERT INTO occurrences(id,board,widget,workflow,incarnation,grant_id,accepted,dispatched)
             SELECT ?1,?2,?3,?4,?5,?6,?7,?8
             WHERE NOT EXISTS (SELECT 1 FROM occurrences WHERE board=?2 AND widget=?3
                AND grant_id=?6 AND dispatched > ?9)
             ON CONFLICT(id) DO NOTHING",
            params![id, grant.dashboard_id, grant.widget_id, grant.workflow_id,
                expected.widget_created_at, grant.id, scheduled, now, now - interval],
        ).map_err(|_| UNAVAILABLE)?;
        tx.commit().map_err(|_| UNAVAILABLE)?;
        Ok(accepted == 1)
    }

    pub fn complete(
        &self,
        run: &WidgetRun,
        expected: &Approval,
        count: u32,
        days: u32,
    ) -> Result<bool> {
        let mut db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| UNAVAILABLE)?;
        if approval(&tx, &run.dashboard_id, &run.widget_id)?.as_ref() != Some(expected) {
            return Ok(false);
        }
        let json = serde_json::to_string(run).map_err(|_| UNAVAILABLE)?;
        let changed = tx
            .execute(
                "UPDATE occurrences SET result=?2 WHERE id=?1 AND result IS NULL",
                params![run.id, json],
            )
            .map_err(|_| UNAVAILABLE)?;
        let cutoff = chrono::Utc::now().timestamp() - i64::from(days) * 86400;
        tx.execute("DELETE FROM occurrences WHERE accepted < ?1", [cutoff])
            .map_err(|_| UNAVAILABLE)?;
        tx.execute(
            "DELETE FROM occurrences WHERE id IN (
            SELECT id FROM occurrences WHERE board=?1 AND widget=?2 AND result IS NOT NULL
            ORDER BY accepted DESC, rowid DESC LIMIT -1 OFFSET ?3
        )",
            params![run.dashboard_id, run.widget_id, count.max(1)],
        )
        .map_err(|_| UNAVAILABLE)?;
        tx.commit().map_err(|_| UNAVAILABLE)?;
        Ok(changed == 1)
    }

    pub fn runs(
        &self,
        board: &str,
        widget: &str,
        workflow: &str,
        incarnation: &str,
        limit: u32,
    ) -> Result<Vec<WidgetRun>> {
        let db = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let mut query = db
            .prepare(
                "SELECT result FROM occurrences WHERE board=?1 AND widget=?2
            AND workflow=?3 AND incarnation=?4 AND result IS NOT NULL
            ORDER BY accepted DESC, rowid DESC LIMIT ?5",
            )
            .map_err(|_| UNAVAILABLE)?;
        let rows = query
            .query_map(
                params![board, widget, workflow, incarnation, limit],
                |row| row.get::<_, String>(0),
            )
            .map_err(|_| UNAVAILABLE)?;
        rows.map(|row| {
            serde_json::from_str(&row.map_err(|_| UNAVAILABLE)?).map_err(|_| UNAVAILABLE)
        })
        .collect()
    }
}

fn approval(db: &Connection, board: &str, widget: &str) -> Result<Option<Approval>> {
    let json: Option<String> = db
        .query_row(
            "SELECT approval FROM grants WHERE board=?1 AND widget=?2",
            params![board, widget],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    json.map(|json| serde_json::from_str(&json).map_err(|_| UNAVAILABLE))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial() -> Approval {
        Approval {
            grant: MonitorGrant {
                id: "grant-1".into(),
                dashboard_id: "board-1".into(),
                widget_id: "widget-1".into(),
                workflow_id: "recipe-1".into(),
                workflow_revision: "revision".into(),
                organization_id: "desktop".into(),
                service_principal: "monitor-1".into(),
                approved_by: "local".into(),
                scopes: vec![],
                actions: vec![],
                read_only: true,
                expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
                revocation_version: 1,
                revoked: false,
            },
            profile_binding: "binding".into(),
            widget_created_at: "incarnation".into(),
        }
    }

    #[test]
    fn accepted_occurrence_survives_restart_and_replaced_or_revoked_grants_cannot_claim() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("monitor.sqlite3");
        let store = Store::open(&path).unwrap();
        let first = store.authorize(initial()).unwrap();
        assert!(store.claim("occurrence-1", &first, 100, 100, 60).unwrap());
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(!store.claim("occurrence-1", &first, 100, 100, 60).unwrap());
        assert!(
            store
                .runs("board-1", "widget-1", "recipe-1", "incarnation", 1)
                .unwrap()
                .is_empty()
        );

        assert!(!store.claim("near-boundary", &first, 120, 123, 60).unwrap());

        let mut next = initial();
        next.grant.id = "grant-2".into();
        let next = store.authorize(next).unwrap();
        assert_eq!(next.grant.revocation_version, 2);
        assert!(store.by_id(&first.grant.id).unwrap().is_none());
        assert!(!store.claim("occurrence-2", &first, 160, 160, 60).unwrap());
        store.revoke("board-1", "widget-1").unwrap();
        assert!(!store.claim("occurrence-2", &next, 160, 160, 60).unwrap());
    }
}
