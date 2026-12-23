use std::sync::Arc;

use chrono::Utc;

use super::AdminStore;
use crate::storage::query_assets::{HistoryPageQuery, ServerQueryHistoryStore};
use datazen::history::QueryHistoryEntry;

fn entry(id: &str, connection_id: &str, database: &str) -> QueryHistoryEntry {
    QueryHistoryEntry {
        id: id.into(),
        connection_id: connection_id.into(),
        database: database.into(),
        schema: None,
        sql: format!("SELECT '{id}'"),
        executed_at: Utc::now(),
        execution_time_ms: 1,
        rows_affected: None,
        success: true,
        error_message: None,
    }
}

#[tokio::test]
async fn query_history_clear_respects_connection_database_and_identity_scope() {
    let admin = Arc::new(AdminStore::open_in_memory().expect("in-memory store"));
    admin.migrate().expect("migrations");
    let owner = ServerQueryHistoryStore::for_identity(admin.clone(), "org-a", "user-a");
    let peer = ServerQueryHistoryStore::for_identity(admin, "org-b", "user-a");
    owner.add(entry("h-app", "cfg-a", "app")).await.unwrap();
    owner
        .add(entry("h-analytics", "cfg-a", "analytics"))
        .await
        .unwrap();
    owner.add(entry("h-peer", "cfg-b", "app")).await.unwrap();
    peer.add(entry("h-other-identity", "cfg-a", "app"))
        .await
        .unwrap();

    assert_eq!(
        owner.clear_scope(Some("cfg-a"), Some("app")).await.unwrap(),
        1
    );
    assert_eq!(owner.clear_scope(Some("cfg-a"), None).await.unwrap(), 1);
    let remaining = owner
        .page(HistoryPageQuery {
            limit: 10,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(remaining.entries.len(), 1);
    assert_eq!(remaining.entries[0].connection_id, "cfg-b");

    assert_eq!(owner.clear_scope(None, None).await.unwrap(), 1);
    let other_identity = peer
        .page(HistoryPageQuery {
            limit: 10,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(other_identity.entries.len(), 1);
    assert_eq!(other_identity.entries[0].id, "h-other-identity");
}
