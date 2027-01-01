use super::*;
use datazen::named_views::{NamedViewRepository as _, NamedViewScope};

fn store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate applies v1..=v9");
    Arc::new(store)
}

fn view(id: &str, name: &str, connection: &str, table: &str, default: bool) -> NamedView {
    NamedView {
        id: id.to_owned(),
        name: name.to_owned(),
        scope: NamedViewScope {
            connection_id: connection.to_owned(),
            database: Some("app".into()),
            schema: None,
            table: table.to_owned(),
        },
        filters: Vec::new(),
        filter_logic: "and".into(),
        raw_where: None,
        sorts: Vec::new(),
        visible_columns: None,
        column_order: None,
        is_default: default,
        created_at: Utc::now(),
        updated_at: None,
    }
}

fn scoped(org: &str, principal: &str, store: &Arc<AdminStore>) -> ServerNamedViewStore {
    ServerNamedViewStore::scoped(org, principal, store.clone())
}

#[tokio::test]
async fn a_saved_collection_round_trips_through_the_rows() {
    let store = store();
    let owner = scoped("org-1", "user-1", &store);
    let mut views = vec![view("", "Alpha", "conn-1", "orders", true)];
    views[0].id = "view-alpha".into();
    owner.save_views(&views).await.expect("save");

    let loaded = owner.load_views().await.expect("load");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "view-alpha");
    assert_eq!(loaded[0].scope.connection_id, "conn-1");
    assert_eq!(loaded[0].scope.database.as_deref(), Some("app"));
    assert_eq!(loaded[0].scope.schema, None);
    assert_eq!(loaded[0].scope.table, "orders");
}

#[tokio::test]
async fn another_principals_collection_is_invisible_and_a_colliding_write_is_refused() {
    let store = store();
    let owner = scoped("org-1", "user-1", &store);
    let other = scoped("org-1", "user-2", &store);
    let foreign_org = scoped("org-2", "user-1", &store);

    owner
        .save_views(&[view("view-x", "Alpha", "conn-1", "orders", false)])
        .await
        .expect("save");

    // CM-05 读越界：别的主体、别的组织读到的都是空集合。
    assert!(other.load_views().await.expect("load").is_empty());
    assert!(foreign_org.load_views().await.expect("load").is_empty());

    // 写越界：撞他人 id 的写入显式失败（不静默改写）。
    let collision = other
        .save_views(&[view("view-x", "Alpha", "conn-1", "orders", false)])
        .await;
    assert!(collision.is_err(), "a cross-boundary id write must fail");

    // 失败写不产生副作用：原记录原样保留。
    let loaded = owner.load_views().await.expect("reload");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "Alpha");
}

#[tokio::test]
async fn a_corrupt_row_is_skipped_instead_of_hiding_the_rest() {
    let store = store();
    let owner = scoped("org-1", "user-1", &store);
    owner
        .save_views(&[
            view("view-a", "Alpha", "conn-1", "orders", false),
            view("view-b", "Beta", "conn-1", "orders", false),
        ])
        .await
        .expect("save");

    {
        let conn = store.lock_for_adapter().expect("lock");
        conn.execute(
            "UPDATE named_views SET view_json = '{not json' WHERE id = 'view-a'",
            [],
        )
        .expect("corrupt one row");
    }

    let loaded = owner.load_views().await.expect("load");
    assert_eq!(loaded.len(), 1, "the damaged entry is skipped");
    assert_eq!(loaded[0].id, "view-b");
}
