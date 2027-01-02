//! Actual router + management SQLite, existing cookie/role authority and
//! exact persistent readback; no external authentication or query execution.
use super::super::test_support::{Fixture, Login, ORG, OTHER};
use super::*;
use serde_json::{json, Value};

const PATH: &str = "/api/v1/settings/sql-snippets";
const LEGACY: &str = "/api/v1/settings";

fn row(id: &str, prefix: &str) -> SqlSnippet {
    SqlSnippet {
        id: id.into(),
        prefix: prefix.into(),
        description_key: "原始说明".into(),
        template: "SELECT 1 /* never executed */".into(),
    }
}

fn update(who: &Login, mutation: SnippetMutation) -> Value {
    json!({"organizationId":who.organization,"principalId":who.principal,"mutation":mutation})
}

#[tokio::test]
async fn member_real_row_mutations_exact_cas_and_idempotent_add_keep_scope() {
    let f = Fixture::new();
    let admin = f.login(ORG, "first");
    let member = f.login(ORG, "peer");
    let foreign = f.login(OTHER, "foreign");
    let (status, fresh) = member.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        fresh,
        json!({"organizationId":ORG,"principalId":"peer","snippets":[],"changed":false})
    );
    assert!(f.sections(ORG).is_empty());
    let foreign_row = row("a", "foreign");
    let (status, _) = foreign
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(
                &foreign,
                SnippetMutation::Add {
                    snippet: foreign_row.clone(),
                },
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let foreign_before = f.sections(OTHER);
    let a = row("a", "aa");
    let b = row("b", "bb");
    let add = update(&member, SnippetMutation::Add { snippet: a.clone() });
    let (status, first) = member.call(&f.app, "PATCH", PATH, add.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["snippets"], json!([a]));
    assert_eq!(first["changed"], true);
    let before_retry = f.sections(ORG);
    let (status, same) = member.call(&f.app, "PATCH", PATH, add).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same["changed"], false);
    assert_eq!(f.sections(ORG), before_retry);
    let (status, second) = admin
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(&admin, SnippetMutation::Add { snippet: b.clone() }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["snippets"], json!([a, b]));
    let mut edited = a.clone();
    edited.prefix = "aa_new".into();
    edited.description_key = "已修改".into();
    let (status, next) = member
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(
                &member,
                SnippetMutation::Replace {
                    expected: a.clone(),
                    replacement: edited.clone(),
                },
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(next["snippets"], json!([edited, b]));
    let saved = f.sections(ORG);
    for wrong in [
        SnippetMutation::Delete {
            expected: a.clone(),
        },
        SnippetMutation::Add { snippet: a.clone() },
        SnippetMutation::Replace {
            expected: a.clone(),
            replacement: edited.clone(),
        },
    ] {
        let (status, conflict) = admin
            .call(&f.app, "PATCH", PATH, update(&admin, wrong))
            .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(conflict["code"], "contextConflict");
        assert_eq!(f.sections(ORG), saved);
    }
    let (status, _) = admin
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(
                &admin,
                SnippetMutation::Add {
                    snippet: row("duplicate", "BB"),
                },
            ),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(f.sections(ORG), saved);
    let (status, removed) = admin
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(&admin, SnippetMutation::Delete { expected: edited }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(removed["snippets"], json!([b]));
    let (status, old_sdk) = member.call(&f.app, "GET", LEGACY, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(old_sdk["preferences"]["sqlSnippets"], json!([b]));
    assert_eq!(f.sections(OTHER), foreign_before);
    let (status, peer_view) = foreign.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(peer_view["snippets"], json!([foreign_row]));
}

#[tokio::test]
async fn narrow_leaf_preserves_actual_peer_settings_and_opaque_sections_byte_for_byte() {
    use rusqlite::params;
    let f = Fixture::new();
    let first = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let a = row("a", "aa");
    let (_, document) = first.call(&f.app, "GET", LEGACY, Value::Null).await;
    let mut old = document;
    old["preferences"]["sqlSnippets"] = json!([a]);
    let (status, _) = first
        .call(&f.app, "PUT", LEGACY, json!({"settings":old}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, observed) = first.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(observed["snippets"], json!([a]));
    let (_, mut peer_doc) = peer.call(&f.app, "GET", LEGACY, Value::Null).await;
    peer_doc["preferences"]["editorFontSize"] = json!(19);
    peer_doc["preferences"]["wappSettings"] = json!({"opaque":{"keep":[1,"peer"]}});
    let (status, _) = peer
        .call(&f.app, "PUT", LEGACY, json!({"settings":peer_doc}))
        .await;
    assert_eq!(status, StatusCode::OK);
    {
        let conn = f.store.lock_for_adapter().unwrap();
        conn.execute("UPDATE server_settings SET settings_json=json_set(settings_json,'$.unknownFuture',json(?2)) WHERE organization_id=?1 AND section='preferences'",
            params![ORG, r#"{"exact":9223372036854775807,"unicode":"试验"}"#]).unwrap();
        conn.execute("INSERT INTO server_settings(organization_id,section,settings_json,created_at,updated_at) VALUES (?1,'opaque-section',' { \"opaque\": 1 } ','seed','seed')",[ORG]).unwrap();
    }
    let before = f.sections(ORG);
    let b = row("b", "bb");
    let (status, _) = first
        .call(
            &f.app,
            "PATCH",
            PATH,
            update(&first, SnippetMutation::Add { snippet: b.clone() }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let after = f.sections(ORG);
    assert_eq!(before.len(), after.len());
    for (old, new) in before.iter().zip(&after) {
        if old.0 == "preferences" {
            let mut expected: Value = serde_json::from_str(&old.1).unwrap();
            expected["sqlSnippets"] = json!([a, b]);
            assert_eq!(serde_json::from_str::<Value>(&new.1).unwrap(), expected);
            assert_eq!(old.2, new.2);
        } else {
            assert_eq!(old, new);
        }
    }
}

#[tokio::test]
async fn fixed_read_and_write_login_proof_and_malformed_inventory_never_mutate() {
    use axum::{body::Body, http::Request};
    use rusqlite::params;
    use tower::ServiceExt;
    let f = Fixture::new();
    let one = f.login(ORG, "first");
    let replacement = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let foreign = f.login(OTHER, "foreign");
    let mutation = SnippetMutation::Add {
        snippet: row("a", "aa"),
    };
    let body = update(&one, mutation);
    for method in ["GET", "HEAD"] {
        let denied = replacement
            .request(&f.app, method, PATH, Value::Null, Some(&one.csrf))
            .await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let unsigned = one.request(&f.app, method, PATH, Value::Null, None).await;
        assert_eq!(unsigned.status(), StatusCode::FORBIDDEN);
        let current = replacement
            .request(&f.app, method, PATH, Value::Null, Some(&replacement.csrf))
            .await;
        assert_eq!(current.status(), StatusCode::OK);
        assert_eq!(current.headers().get(CACHE_CONTROL).unwrap(), "no-store");
    }
    let unauthed = f
        .app
        .clone()
        .oneshot(Request::get(PATH).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(unauthed.status(), StatusCode::UNAUTHORIZED);
    for who in [&peer, &foreign] {
        let (status, _) = who.call(&f.app, "PATCH", PATH, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = replacement
        .with_header(&f.app, "PATCH", PATH, body.clone(), &one.csrf)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(f.sections(ORG).is_empty());
    assert!(f.sections(OTHER).is_empty());
    let old = replacement
        .request(&f.app, "GET", LEGACY, Value::Null, None)
        .await;
    assert_eq!(old.status(), StatusCode::OK); // old legacy unpinned read unchanged
    for raw in [
        r#"{}"#.to_owned(),
        r#"[[]]"#.to_owned(),
        r#"{"sqlSnippets":[],"sqlSnippets":[]}"#.to_owned(),
        r#"{"sqlSnippets":"wrong"}"#.to_owned(),
        json!({"sqlSnippets":[row("same","a"),row("same","b")]}).to_string(),
    ] {
        f.store.lock_for_adapter().unwrap().execute(
            "INSERT INTO server_settings(organization_id,section,settings_json,created_at,updated_at)
             VALUES (?1,'preferences',?2,'seed','seed') ON CONFLICT(organization_id,section)
             DO UPDATE SET settings_json=excluded.settings_json",
            params![ORG,raw],
        ).unwrap();
        let before = f.sections(ORG);
        let (status, read) = one.call(&f.app, "GET", PATH, Value::Null).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(read["code"], "serviceUnavailable");
        let (status, write) = one.call(&f.app, "PATCH", PATH, body.clone()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(write["code"], "serviceUnavailable");
        assert_eq!(f.sections(ORG), before);
    }
}

#[tokio::test]
async fn oversized_candidate_rolls_back_real_storage_without_materializing_row() {
    use datazen::settings::snippets::MAX_SNIPPET_COLLECTION_BYTES;
    assert_eq!(
        MAX_SNIPPET_COLLECTION_BYTES,
        crate::http::router::MAX_BODY_BYTES
    );
    let f = Fixture::new();
    let store = ServerSettingsStore::scoped(ORG, f.store.clone());
    let mut large = row("large", "large");
    large.template = "x".repeat(MAX_SNIPPET_COLLECTION_BYTES);
    assert!(matches!(
        store
            .mutate_sql_snippets(SnippetMutation::Add { snippet: large })
            .await
            .unwrap(),
        SnippetWrite::Rejected(SnippetMutationError::TooLarge)
    ));
    assert!(f.sections(ORG).is_empty());
}
