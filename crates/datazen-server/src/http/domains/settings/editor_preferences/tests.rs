use super::super::test_support::{Fixture, Login, ORG, OTHER};
use super::*;
use serde_json::{json, Value};

const PATH: &str = "/api/v1/settings/editor";
fn body(who: &Login, change: Value) -> Value {
    json!({"organizationId":who.organization,"principalId":who.principal,"change":change})
}
fn change(field: &str, expected: Value, requested: Value) -> Value {
    json!({"field":field,"expected":expected,"requested":requested})
}

#[tokio::test]
async fn real_org_member_and_admin_merge_distinct_editor_leaves_and_reject_same_leaf_stale() {
    let f = Fixture::new();
    let admin = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let foreign = f.login(OTHER, "foreign");
    let (status, fresh) = peer.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fresh["organizationId"], ORG);
    assert_eq!(fresh["principalId"], "peer");
    assert_eq!(fresh["values"]["editorFontSize"], 13);
    assert!(f.sections(ORG).is_empty());
    let (_, noop) = peer
        .call(
            &f.app,
            "PATCH",
            PATH,
            body(&peer, change("fontSize", json!(13), json!(13))),
        )
        .await;
    assert_eq!(noop["changed"], false);
    assert!(f.sections(ORG).is_empty());
    assert_eq!(
        foreign
            .call(
                &f.app,
                "PATCH",
                PATH,
                body(&foreign, change("fontSize", json!(13), json!(15)))
            )
            .await
            .0,
        StatusCode::OK
    );
    let other_before = f.sections(OTHER);
    let a = body(&admin, change("fontSize", json!(13), json!(21)));
    let b = body(
        &peer,
        change("includeTablePrefix", json!(true), json!(false)),
    );
    let (a, b) = tokio::join!(
        admin.call(&f.app, "PATCH", PATH, a),
        peer.call(&f.app, "PATCH", PATH, b)
    );
    assert_eq!(a.0, StatusCode::OK);
    assert_eq!(b.0, StatusCode::OK);
    let (_, snapshot) = peer.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(snapshot["values"]["editorFontSize"], 21);
    assert_eq!(
        snapshot["values"]["editorCompletionIncludeTablePrefix"],
        false
    );
    let font = snapshot["values"]["editorFontFamily"].clone();
    for step in [
        change("fontFamily", font, json!("system")),
        change("syntaxTheme", json!(null), json!("dracula")),
        change("quotePolicy", json!("unquoted"), json!("always")),
    ] {
        assert_eq!(
            peer.call(&f.app, "PATCH", PATH, body(&peer, step)).await.0,
            StatusCode::OK
        );
    }
    let (_, legacy) = admin
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    assert_eq!(legacy["preferences"]["editorFontSize"], 21);
    assert_eq!(legacy["preferences"]["editorFontFamily"], "monospace");
    assert_eq!(legacy["preferences"]["sqlSyntaxTheme"], "dracula");
    assert_eq!(
        legacy["preferences"]["editorCompletionQuotePolicy"],
        "always"
    );
    assert_eq!(
        legacy["preferences"]["editorCompletionIncludeTablePrefix"],
        false
    );
    let saved = f.sections(ORG);
    let (status, err) = admin
        .call(
            &f.app,
            "PATCH",
            PATH,
            body(&admin, change("fontSize", json!(13), json!(22))),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(err["code"], "contextConflict");
    assert_eq!(f.sections(ORG), saved);
    assert_eq!(f.sections(OTHER), other_before);
}

#[tokio::test]
async fn unknown_values_snippets_language_and_unrelated_sections_are_preserved() {
    let f = Fixture::new();
    let admin = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    let (_, mut legacy) = admin
        .call(&f.app, "GET", "/api/v1/settings", Value::Null)
        .await;
    // Old whole-document writer legitimately accepted arbitrary CSS/theme values.
    legacy["preferences"]["editorFontFamily"] = json!("old CSS ");
    legacy["preferences"]["sqlSyntaxTheme"] = json!("future-theme");
    legacy["preferences"]["editorFontSize"] = json!(40);
    assert_eq!(
        admin
            .call(
                &f.app,
                "PUT",
                "/api/v1/settings",
                json!({"settings":legacy})
            )
            .await
            .0,
        StatusCode::OK
    );
    {
        let conn = f.store.lock_for_adapter().unwrap();
        conn.execute("UPDATE server_settings SET settings_json=json_set(settings_json,'$.future',json(?2),'$.editorCompletionQuotePolicy','unknown-quote') WHERE organization_id=?1 AND section='preferences'",rusqlite::params![ORG,r#"{"keep":[1,"中文"]}"#]).unwrap();
        conn.execute("INSERT INTO server_settings(organization_id,section,settings_json,created_at,updated_at) VALUES (?1,'unknown',' { \"opaque\": 1 } ','seed','seed')",[ORG]).unwrap();
    }
    let (_, snapshot) = peer.call(&f.app, "GET", PATH, Value::Null).await;
    assert_eq!(snapshot["values"]["editorFontFamily"], "old CSS ");
    assert_eq!(snapshot["values"]["sqlSyntaxTheme"], "future-theme");
    assert_eq!(
        snapshot["values"]["editorCompletionQuotePolicy"],
        "unknown-quote"
    );
    assert_eq!(snapshot["values"]["editorFontSize"], 40);
    let before = f.sections(ORG);
    let (status, reply) = peer
        .call(
            &f.app,
            "PATCH",
            PATH,
            body(
                &peer,
                change("includeTablePrefix", json!(true), json!(false)),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["values"]["sqlSyntaxTheme"], "future-theme");
    let after = f.sections(ORG);
    for (old, new) in before.iter().zip(after.iter()) {
        assert_eq!(old.0, new.0);
        if old.0 == "preferences" {
            let mut original: Value = serde_json::from_str(&old.1).unwrap();
            original["editorCompletionIncludeTablePrefix"] = json!(false);
            let actual: Value = serde_json::from_str(&new.1).unwrap();
            assert_eq!(actual, original);
            assert_eq!(old.2, new.2);
        } else {
            assert_eq!(old, new);
        }
    }
    assert_eq!(
        admin
            .call(
                &f.app,
                "PATCH",
                PATH,
                body(&admin, change("fontSize", json!(40), json!(25)))
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(f.sections(ORG), after);
    let (_, confirmed) = admin
        .call(
            &f.app,
            "PATCH",
            PATH,
            body(&admin, change("fontSize", json!(40), json!(13))),
        )
        .await;
    assert_eq!(confirmed["values"]["editorFontSize"], 13);
    assert_eq!(confirmed["values"]["editorFontFamily"], "old CSS ");
}

#[tokio::test]
async fn pinned_read_write_identity_wrong_type_duplicate_and_missing_expected_fail_closed() {
    let f = Fixture::new();
    let admin = f.login(ORG, "first");
    let rotated = f.login(ORG, "first");
    let peer = f.login(ORG, "peer");
    for method in ["GET", "HEAD"] {
        assert_eq!(
            admin
                .request(&f.app, method, PATH, Value::Null, None)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            rotated
                .request(&f.app, method, PATH, Value::Null, Some(&admin.csrf))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        let current = rotated
            .request(&f.app, method, PATH, Value::Null, Some(&rotated.csrf))
            .await;
        assert_eq!(current.status(), StatusCode::OK);
        assert_eq!(current.headers().get(CACHE_CONTROL).unwrap(), "no-store");
    }
    let update = body(&admin, change("fontSize", json!(13), json!(14)));
    assert_eq!(
        peer.call(&f.app, "PATCH", PATH, update.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        rotated
            .with_header(&f.app, "PATCH", PATH, update.clone(), &admin.csrf)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert!(f.sections(ORG).is_empty());
    assert_eq!(
        admin
            .call(
                &f.app,
                "PATCH",
                PATH,
                body(&admin, json!({"field":"syntaxTheme","requested":"dracula"}))
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert!(f.sections(ORG).is_empty());
    assert_eq!(
        admin.call(&f.app, "PATCH", PATH, update).await.0,
        StatusCode::OK
    );
    {
        let conn = f.store.lock_for_adapter().unwrap();
        conn.execute("UPDATE server_settings SET settings_json='{\"editorFontSize\":14,\"editorFontSize\":15}' WHERE organization_id=?1 AND section='preferences'",[ORG]).unwrap();
    }
    let damaged = f.sections(ORG);
    assert_eq!(
        admin.call(&f.app, "GET", PATH, Value::Null).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        admin
            .call(
                &f.app,
                "PATCH",
                PATH,
                body(&admin, change("fontSize", json!(14), json!(13)))
            )
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(f.sections(ORG), damaged);
}
