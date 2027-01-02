use super::*;

fn item(id: &str, prefix: &str, sql: &str) -> SqlSnippet {
    SqlSnippet {
        id: id.into(),
        prefix: prefix.into(),
        template: sql.into(),
        description_key: "query.custom.中文".into(),
    }
}

fn reply(org: &str, principal: &str, rows: &[SqlSnippet], changed: bool) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "organizationId": org,
        "principalId": principal,
        "snippets": rows,
        "changed": changed
    }))
    .unwrap()
}

#[test]
fn exact_owned_inventory_distinguishes_empty_success_unknown_and_foreign_login() {
    let empty = reply("org", "one", &[], false);
    assert_eq!(
        decode(&empty, "org", "one", Witness::Refresh),
        Ok(Outcome::Refreshed(vec![]))
    );
    let rows = vec![item("id", "custom", "SELECT '中文'")];
    let response = reply("org", "one", &rows, false);
    assert!(matches!(
        decode(&response, "org", "two", Witness::Refresh),
        Err(Error::Stale)
    ));
    assert!(matches!(
        decode(&response, "other", "one", Witness::Refresh),
        Err(Error::Stale)
    ));
    assert!(matches!(
        decode(b"{}", "org", "one", Witness::Refresh),
        Err(Error::Unavailable)
    ));
    let Ok(Outcome::Refreshed(decoded)) = decode(&response, "org", "one", Witness::Refresh) else {
        panic!("readback")
    };
    assert_eq!(
        exact_row(decoded.into_iter().next().unwrap()),
        Ok(rows[0].clone())
    );
    assert_eq!(
        decode(
            &reply("org", "one", &[rows[0].clone(), rows[0].clone()], false),
            "org",
            "one",
            Witness::Refresh
        ),
        Err(Error::Unavailable)
    );
    assert_eq!(
        decode(
            &reply("org", "one", &rows, true),
            "org",
            "one",
            Witness::Refresh
        ),
        Err(Error::Stale)
    );
}

#[test]
fn only_explicit_add_gets_a_new_id_and_readback_must_confirm_exact_row() {
    let (body, witness) = prepare(
        Request::AddSettings {
            prefix: "qa".into(),
            sql: "SELECT '中文'".into(),
            description: "query.custom.中文".into(),
        },
        "org",
        "one",
        || Ok("fresh-id".into()),
    )
    .unwrap();
    let row = item("fresh-id", "qa", "SELECT '中文'");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body.unwrap()).unwrap(),
        serde_json::json!({
            "organizationId": "org", "principalId": "one", "mutation": {
                "operation": "add", "snippet": row
            }
        })
    );
    assert!(matches!(
        decode(
            &reply("org", "one", &[row.clone()], true),
            "org",
            "one",
            witness
        ),
        Ok(Outcome::Applied(_))
    ));
    assert!(matches!(
        decode(
            &reply("org", "one", &[row.clone()], false),
            "org",
            "one",
            Witness::Upsert(row.clone())
        ),
        Ok(Outcome::Unchanged(_))
    ));
    assert_eq!(
        decode(
            &reply(
                "org",
                "one",
                &[item("fresh-id", "qa", "foreign edit")],
                true
            ),
            "org",
            "one",
            Witness::Upsert(row)
        ),
        Err(Error::Stale)
    );
    assert!(matches!(
        prepare(Request::Refresh, "org", "one", || panic!(
            "refresh never creates an ID"
        )),
        Ok((None, Witness::Refresh))
    ));
}

#[test]
fn exact_edit_delete_use_original_id_and_all_fields_never_name_only() {
    let original = item("legacy", "old prefix ", " SELECT 1 ");
    let Ok(Outcome::Refreshed(mut rows)) = decode(
        &reply("org", "one", &[original.clone()], false),
        "org",
        "one",
        Witness::Refresh,
    ) else {
        panic!("readback")
    };
    let observed = rows.pop().unwrap();
    let (body, witness) = prepare(
        Request::EditSettings {
            expected: observed.clone(),
            prefix: original.prefix.clone(),
            sql: "SELECT 2".into(),
            description: original.description_key.clone(),
        },
        "org",
        "one",
        || panic!("edit never creates ID"),
    )
    .unwrap();
    let replacement = item("legacy", "old prefix ", "SELECT 2");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body.unwrap()).unwrap(),
        serde_json::json!({
            "organizationId": "org", "principalId": "one", "mutation": {
                "operation": "replace", "expected": original, "replacement": replacement
            }
        })
    );
    assert!(matches!(
        decode(
            &reply("org", "one", &[replacement.clone()], true),
            "org",
            "one",
            witness
        ),
        Ok(Outcome::Applied(_))
    ));
    let (body, witness) = prepare(Request::Delete { expected: observed }, "org", "one", || {
        panic!("delete never creates ID")
    })
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body.unwrap()).unwrap(),
        serde_json::json!({
            "organizationId": "org", "principalId": "one", "mutation": {"operation": "delete", "expected": original}
        })
    );
    assert!(matches!(
        decode(
            &reply(
                "org",
                "one",
                &[item("other", "old prefix ", "SELECT 1")],
                true
            ),
            "org",
            "one",
            witness
        ),
        Ok(Outcome::Applied(_))
    ));
    assert_eq!(
        decode(
            &reply("org", "one", &[], false),
            "org",
            "one",
            Witness::Delete("legacy".into())
        ),
        Err(Error::Stale)
    );
    assert!(matches!(
        prepare(
            Request::Delete {
                expected: Snippet {
                    name: "demo".into(),
                    sql: "SELECT 1".into(),
                    metadata: None
                }
            },
            "org",
            "one",
            || panic!("no id")
        ),
        Err(Error::Invalid)
    ));
    assert!(matches!(
        prepare(
            Request::Add {
                name: "demo".into(),
                sql: "SELECT 1".into()
            },
            "org",
            "one",
            || panic!("no legacy add")
        ),
        Err(Error::Unsupported)
    ));
}
