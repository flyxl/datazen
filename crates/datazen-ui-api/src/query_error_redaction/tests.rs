use super::*;
use serde_json::json;

#[test]
fn sensitive_keys_follow_the_word_and_pattern_vocabulary() {
    for key in [
        "password",
        "Password",
        "apiKey",
        "auth-token",
        "client_secret",
        "ACCESS_TOKEN",
        "encryptionKey",
        "dbPassword",
        "passphrase",
        "oauth_token",
    ] {
        assert!(is_sensitive_key(key), "{}", key);
    }
    for key in ["name", "host", "port", "serverVersion", "sql", "database"] {
        assert!(!is_sensitive_key(key), "{}", key);
    }
    assert!(is_result_key("rows"));
    assert!(is_result_key("resultSets"));
    assert!(is_result_key("queryResultRows"));
    assert!(!is_result_key("tableName"));
}

#[test]
fn every_result_name_and_secret_prefix_suffix_pair_is_pinned() {
    for key in RESULT_KEY_NAMES {
        assert!(is_result_key(key), "{}", key);
    }
    for prefix in [
        "api",
        "auth",
        "oauth",
        "access",
        "refresh",
        "client",
        "private",
        "encryption",
        "signing",
    ] {
        for suffix in SECRET_SUFFIXES {
            let key = format!("{prefix}{suffix}");
            assert!(is_sensitive_key(&key), "{}", key);
        }
    }
    // camelCase spellings take the `keyWords` split before the pattern.
    assert!(is_sensitive_key("apiToken"));
    assert!(is_sensitive_key("signingKey"));
    assert!(is_sensitive_key("refreshCredential"));
}

#[test]
fn assignments_uri_and_bearer_secrets_are_redacted() {
    // React replaces the whole matched assignment (key + separator +
    // value) with `[REDACTED]`, so the key itself disappears too.
    assert_eq!(
        redact_sensitive_plain_text("password= hunter2 ; host=db"),
        "[REDACTED] ; host=db"
    );
    assert_eq!(
        redact_sensitive_plain_text("{\"api_key\": \"abc123\"}"),
        "{[REDACTED]}"
    );
    assert_eq!(
        redact_sensitive_plain_text("postgres://alice:s3cr3t@db.local/x"),
        "postgres://[REDACTED]@db.local/x"
    );
    // The Bearer pass runs first; then `Authorization:` is itself a
    // sensitive assignment, so its value (the first Bearer token word)
    // is redacted again.
    assert_eq!(
        redact_sensitive_plain_text("Authorization: Bearer abc.def"),
        "[REDACTED] [REDACTED]"
    );
    // A non-sensitive assignment keeps its value verbatim.
    assert_eq!(
        redact_sensitive_plain_text("host=db.local"),
        "host=db.local"
    );
}

#[test]
fn structured_text_drops_result_rows_and_secret_fields() {
    let input = json!({
        "columns": [{ "name": "id", "type": "int" }],
        "rows": [{ "id": 1 }],
        "apiKey": "abc",
        "nested": { "password": "x", "table": "users" },
        "note": "password=secret",
    });
    let sanitized: Value =
        serde_json::from_str(&redact_sensitive_text(&input.to_string())).unwrap();
    let object = sanitized
        .as_object()
        .expect("sanitized schema is an object");
    assert!(!object.contains_key("rows"));
    assert!(!object.contains_key("apiKey"));
    assert_eq!(object["nested"]["table"], "users");
    assert!(!object["nested"]
        .as_object()
        .unwrap()
        .contains_key("password"));
    assert_eq!(object["note"], "[REDACTED]");
    assert_eq!(object["columns"][0]["name"], "id");
}

#[test]
fn json_shaped_text_uses_the_structured_redactor() {
    let text = r#"{"token":"abc123","host":"db.local"}"#;
    let redacted = redact_sensitive_text(text);
    let parsed: Value = serde_json::from_str(&redacted).unwrap();
    assert_eq!(parsed["host"], "db.local");
    assert!(parsed.get("token").is_none());
    // Non-JSON text falls through to the plain-text redactor (which
    // drops the matched key/separator along with the value).
    assert_eq!(redact_sensitive_text("token=abc"), "[REDACTED]");
}

#[test]
fn depth_array_and_key_bounds_hold() {
    let deep = json!({"a":{"b":{"c":{"d":{"e":"x"}}}}});
    let sanitized: Value = serde_json::from_str(&redact_sensitive_text(&deep.to_string())).unwrap();
    assert_eq!(sanitized["a"]["b"]["c"]["d"], "[truncated]");
    let many = json!({"x": (0..150).collect::<Vec<_>>()});
    let sanitized: Value = serde_json::from_str(&redact_sensitive_text(&many.to_string())).unwrap();
    assert_eq!(sanitized["x"].as_array().map(Vec::len), Some(100));
    let mut object = Map::new();
    for index in 0..150 {
        object.insert(format!("k{index:03}"), json!(index));
    }
    let sanitized: Value =
        serde_json::from_str(&redact_sensitive_text(&Value::Object(object).to_string())).unwrap();
    assert_eq!(sanitized.as_object().map(Map::len), Some(100));
    // UTF-16 truncation matches JS `.slice(0, 4000)`: a surrogate pair
    // counts as two units, not one scalar value.
    let long = "x".repeat(4_100);
    assert_eq!(redact_sensitive_text(&long).chars().count(), 4_000);
    assert_eq!(
        redact_sensitive_text(&"😀".repeat(2_001)).chars().count(),
        2_000
    );
}

#[test]
fn structured_text_redacts_uri_credentials_without_damaging_plain_hosts() {
    let input = json!({
        "uri": "postgres://alice:fixture-password@db.local/app",
        "userOnlyUri": "postgres://alice@db.local/app",
        "host": "db.local"
    });
    let sanitized: Value =
        serde_json::from_str(&redact_sensitive_text(&input.to_string())).unwrap();
    assert_eq!(sanitized["uri"], "postgres://[REDACTED]@db.local/app");
    assert_eq!(
        sanitized["userOnlyUri"],
        "postgres://[REDACTED]@db.local/app"
    );
    assert_eq!(sanitized["host"], "db.local");
}
