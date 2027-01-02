//! Exercise the actual authenticated router and SQLite language leaf.
use super::*;
use super::super::test_support::{Fixture, Login, ORG, OTHER};
use axum::{body::Body, http::Request};
use serde_json::{json, Value};
use tower::ServiceExt;

const PATH: &str = "/api/v1/settings/language";

impl Login {
    fn update(&self, expected: &str, language: &str) -> Value {
        json!({
            "organizationId": self.organization,
            "principalId": self.principal,
            "expected": expected,
            "language": language
        })
    }
}

#[tokio::test]
async fn first_read_and_noop_do_not_materialize_preference_rows() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let (status, read) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        read,
        json!({"organizationId":ORG,"principalId":"first","language":"en"})
    );
    assert!(f.sections(ORG).is_empty());

    let (status, same) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "en"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same, read);
    assert!(f.sections(ORG).is_empty());

    let (status, changed) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["language"], "zh-CN");
    let sections = f.sections(ORG);
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].0, "preferences");
    // Exact old first-write encoding, not an object comparison via Value.
    let mut original = crate::storage::default_shared_settings().preferences;
    original.language = "zh-CN".into();
    assert_eq!(sections[0].1, serde_json::to_string(&original).unwrap());
    assert_eq!(sections[0].2, sections[0].3);
    let (status, full) = login
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = serde_json::to_value(crate::storage::default_shared_settings()).unwrap();
    expected["preferences"]["language"] = json!("zh-CN");
    assert_eq!(full, expected); // legacy whole-document reader unchanged
}

#[tokio::test]
async fn stale_language_rejects_and_unrelated_peer_write_is_preserved() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let (_, raw) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(raw["language"], "en");

    // A different principal with the existing organization-level settings
    // authority writes a genuine legacy document after that read.
    let (status, mut document) = peer
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    assert_eq!(status, StatusCode::OK);
    document["preferences"]["editorFontSize"] = json!(17);
    document["preferences"]["wappSettings"] = json!({"opaque":{"keep":[1,"peer"]}});
    let (status, saved) = peer
        .call(
            &f.app,
            "PUT",
            "/api/v1/settings",
            json!({"settings":document}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved, document);
    let before = f.sections(ORG);

    let (status, changed) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["language"], "zh-CN");
    let after = f.sections(ORG);
    assert_eq!(before.len(), after.len());
    for (old, new) in before.iter().zip(&after) {
        if old.0 == "preferences" {
            let mut expected: Value = serde_json::from_str(&old.1).unwrap();
            expected["language"] = json!("zh-CN");
            assert_eq!(serde_json::from_str::<Value>(&new.1).unwrap(), expected);
            assert_eq!(old.2, new.2);
        } else {
            assert_eq!(old, new);
        }
    }

    let (status, conflict) = peer
        .call(&f.app, "PATCH", PATH, peer.update("en", "en"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["code"], "contextConflict");
    assert_eq!(f.sections(ORG), after);
    let (status, observed) = peer.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        observed,
        json!({"organizationId":ORG,"principalId":"peer","language":"zh-CN"})
    );
    assert_eq!(f.sections(ORG), after);
}

#[tokio::test]
async fn identity_and_real_login_csrf_binding_refuse_stale_or_foreign_writes() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let foreign = f.login(OTHER, "foreign");
    let replacement = f.login(ORG, "first"); // same principal, different real cookie login
    let response = f
        .app
        .clone()
        .oneshot(Request::get(PATH).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    for (actor, arguments) in [
        (&foreign, login.update("en", "zh-CN")),
        (&peer, login.update("en", "zh-CN")),
    ] {
        let (status, _) = actor.call(&f.app, "PATCH", PATH, arguments).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _) = replacement
        .with_header(
            &f.app,
            "PATCH",
            PATH,
            login.update("en", "zh-CN"),
            &login.csrf,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "old CSRF cannot authorize a newly logged-in session"
    );
    assert!(f.sections(ORG).is_empty());
    assert!(f.sections(OTHER).is_empty());

    let (status, _) = replacement
        .call(&f.app, "PATCH", PATH, replacement.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, independent) = foreign.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        independent,
        json!({"organizationId":OTHER,"principalId":"foreign","language":"en"})
    );
    assert!(f.sections(OTHER).is_empty());
}

#[tokio::test]
async fn custom_and_forward_fields_survive_and_invalid_leaf_never_writes() {
    use rusqlite::params;
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    let mut preferences =
        serde_json::to_value(crate::storage::default_shared_settings().preferences).unwrap();
    preferences["language"] = json!("custom:fixture");
    preferences["unknownFuture"] = json!({"nested":[true,{"μ":"opaque"}], "max": i64::MAX, "min": i64::MIN});
    let raw = format!(" \n{} \n", serde_json::to_string(&preferences).unwrap());
    f.store.lock_for_adapter().unwrap().execute(
        "INSERT INTO server_settings (organization_id, section, settings_json, created_at, updated_at)
         VALUES (?1, 'preferences', ?2, 'seed', 'seed')",
        params![ORG, raw],
    ).unwrap();
    let before = f.sections(ORG);
    let (status, receipt) = login.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(receipt["language"], "custom:fixture");
    assert_eq!(f.sections(ORG), before);
    let (status, _) = login
        .call(
            &f.app,
            "PATCH",
            PATH,
            login.update("custom:fixture", "unknown"),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = login
        .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(f.sections(ORG), before);
    let (status, saved) = login
        .call(&f.app, "PATCH", PATH, login.update("custom:fixture", "en"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["language"], "en");
    let updated = f.sections(ORG);
    // The former text-bound mutation's exact SQLite output bytes.
    let legacy_raw: String = f.store.lock_for_adapter().unwrap().query_row(
        "SELECT json_set(?1, '$.language', ?2)",
        params![before[0].1, "en"],
        |row| row.get(0),
    ).unwrap();
    assert_eq!(updated[0].1, legacy_raw);
    preferences["language"] = json!("en");
    assert_eq!(
        serde_json::from_str::<Value>(&updated[0].1).unwrap(),
        preferences
    );
    assert_eq!(updated[0].2, "seed");

    // Ambiguous duplicated field is corruption, not an opportunity to guess.
    f.store
        .lock_for_adapter()
        .unwrap()
        .execute(
            "UPDATE server_settings SET settings_json = ?2
         WHERE organization_id = ?1 AND section = 'preferences'",
            params![ORG, r#"{"language":"en","language":"zh-CN"}"#],
        )
        .unwrap();
    let corrupt = f.sections(ORG);
    assert_eq!(
        login.call(&f.app, "GET", PATH, Value::Null).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        login
            .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(f.sections(ORG), corrupt);
}

#[tokio::test]
async fn ignored_and_aborted_leaf_writes_preserve_exact_errors_and_rollback() {
    use datazen::settings::{
        editor_preferences::EditorPreferenceChange, snippets::SnippetMutation,
        SettingsRepositoryError, SqlSnippet,
    };
    use rusqlite::params;

    for existing in [false, true] {
        for (action, language_error, shared_error) in [
            (
                "IGNORE",
                "Language update was not confirmed.",
                "The preference write was not confirmed.",
            ),
            (
                "ABORT, 'fixture leaf abort'",
                "fixture leaf abort",
                "fixture leaf abort",
            ),
        ] {
            let f = Fixture::new();
            let login = f.login(ORG, "first");
            {
                let conn = f.store.lock_for_adapter().unwrap();
                if existing {
                    let raw = serde_json::to_string(
                        &crate::storage::default_shared_settings().preferences,
                    )
                    .unwrap();
                    conn.execute(
                        "INSERT INTO server_settings VALUES (?1, 'preferences', ?2, 'seed', 'seed')",
                        params![ORG, raw],
                    ).unwrap();
                }
                // Witness a real trigger side effect that must roll back too.
                conn.execute_batch("CREATE TABLE leaf_attempts (marker TEXT NOT NULL);")
                    .unwrap();
                let operation = if existing { "UPDATE" } else { "INSERT" };
                conn.execute_batch(&format!(
                    "CREATE TRIGGER reject_leaf BEFORE {operation} ON server_settings
                     WHEN NEW.organization_id = '{ORG}' AND NEW.section = 'preferences'
                     BEGIN
                       INSERT INTO leaf_attempts VALUES ('attempt');
                       SELECT RAISE({action});
                     END;"
                ))
                .unwrap();
                conn.execute(
                    "INSERT INTO server_settings VALUES (?1, 'other-section', ' { \"opaque\": 1 } ', 'seed', 'seed')",
                    [OTHER],
                ).unwrap();
            }
            let before = f.sections(ORG);
            let other_before = f.sections(OTHER);

            let (status, body) = login
                .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
                .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                body,
                serde_json::to_value(ApiError::new(
                    ApiErrorCode::ServiceUnavailable,
                    format!("backend unavailable: {language_error}"),
                ))
                .unwrap()
            );

            let store = ServerSettingsStore::scoped(ORG, f.store.clone());
            let editor = store
                .mutate_editor_preference(EditorPreferenceChange::FontSize {
                    expected: 13,
                    requested: 14,
                })
                .await;
            let snippets = store
                .mutate_sql_snippets(SnippetMutation::Add {
                    snippet: SqlSnippet {
                        id: "fixture".into(),
                        prefix: "fixture".into(),
                        description_key: "fixture".into(),
                        template: "SELECT 1".into(),
                    },
                })
                .await;
            let expected = SettingsRepositoryError::BackendUnavailable(shared_error.into());
            assert_eq!(editor.err().unwrap(), expected);
            assert_eq!(snippets.err().unwrap(), expected);
            assert_eq!(f.sections(ORG), before);
            assert_eq!(f.sections(OTHER), other_before);
            let attempts: usize = f
                .store
                .lock_for_adapter()
                .unwrap()
                .query_row("SELECT count(*) FROM leaf_attempts", [], |row| row.get(0))
                .unwrap();
            assert_eq!(attempts, 0);
        }
    }
}

#[tokio::test]
async fn confirmed_language_with_zero_outer_affected_rows_keeps_legacy_readback() {
    let f = Fixture::new();
    let login = f.login(ORG, "first");
    assert_eq!(
        login
            .call(&f.app, "PATCH", PATH, login.update("en", "zh-CN"))
            .await
            .0,
        StatusCode::OK,
    );
    {
        let conn = f.store.lock_for_adapter().unwrap();
        conn.execute_batch(
            "CREATE TRIGGER confirm_leaf BEFORE UPDATE ON server_settings
             WHEN NEW.updated_at != 'confirmed-by-trigger'
             BEGIN
               UPDATE server_settings
               SET settings_json = NEW.settings_json, updated_at = 'confirmed-by-trigger'
               WHERE organization_id = OLD.organization_id AND section = OLD.section;
               SELECT RAISE(IGNORE);
             END;",
        )
        .unwrap();
    }
    let before = f.sections(ORG);
    let (status, body) = login
        .call(&f.app, "PATCH", PATH, login.update("zh-CN", "en"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"organizationId":ORG,"principalId":"first","language":"en"})
    );
    let after = f.sections(ORG);
    let legacy_raw: String = f
        .store
        .lock_for_adapter()
        .unwrap()
        .query_row(
            "SELECT json_set(?1, '$.language', ?2)",
            rusqlite::params![before[0].1, "en"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(after[0].1, legacy_raw);
    assert_eq!(after[0].2, before[0].2);
    assert_eq!(after[0].3, "confirmed-by-trigger");
}
