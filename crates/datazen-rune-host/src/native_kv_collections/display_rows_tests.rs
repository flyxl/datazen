use super::*;

#[test]
fn list_pages_require_checked_aligned_offsets_and_genuine_lookahead() {
    assert_eq!(list_stop(0), None);
    assert_eq!(list_stop(17), None);
    assert_eq!(list_stop(16), Some(32));
    assert_eq!(list_stop(KV_LIST_MAX_OFFSET), Some(KV_LIST_MAX_OFFSET + 16));
    assert_eq!(list_stop(KV_LIST_MAX_OFFSET + 16), None);
    assert_eq!(list_stop(usize::MAX), None);

    let sixteen = vec!["seen"; KV_LIST_PAGE_SIZE];
    let mut more = sixteen.clone();
    more.push("lookahead");
    assert!(
        !list_response(&json!({"items": sixteen}), 0)
            .unwrap()
            .has_next
    );
    assert!(
        list_response(&json!({"items": more.clone()}), 0)
            .unwrap()
            .has_next
    );
    let page = list_response(&json!({"items": more.clone()}), 16).unwrap();
    assert_eq!(page.offset, 16);
    assert_eq!(page.rows.len(), 16);
    assert_eq!(page.rows[0], (16, "seen".into()));
    assert_eq!(page.rows[15], (31, "seen".into()));
    assert!(page.has_next);
    assert!(
        !list_response(&json!({"items": more}), KV_LIST_MAX_OFFSET)
            .unwrap()
            .has_next
    );
    assert_eq!(
        list_response(&json!({"items": []}), 16).unwrap().rows,
        vec![]
    );
    assert!(list_response(&json!({"items": [5]}), 16).is_none());
    assert!(list_response(&json!({"items": vec!["excess"; 18]}), 16).is_none());
}

#[test]
fn typed_rows_preserve_list_indices_members_scores_and_stream_fields() {
    assert_eq!(
        display_rows(Collection::List, &json!({"items":["alpha","beta"]})),
        Some(KvCollectionPreview::List(vec![
            (0, "alpha".into()),
            (1, "beta".into())
        ]))
    );
    assert_eq!(
        display_rows(Collection::Set, &json!({"members":["雪"],"cursor":39})),
        Some(KvCollectionPreview::Set(vec!["雪".into()]))
    );
    assert_eq!(
        display_rows(
            Collection::SortedSet,
            &json!({"members":[{"member":"one","score":-4.25}]})
        ),
        Some(KvCollectionPreview::ZSet(vec![(
            "one".into(),
            "-4.25".into()
        )]))
    );
    assert_eq!(
        display_rows(
            Collection::Stream,
            &json!({"entries":[{"id":"42-1","fields":{"x":"y"}}]})
        ),
        Some(KvCollectionPreview::Stream(vec![KvStreamPreviewRow {
            id: "42-1".into(),
            fields: vec![("x".into(), "y".into())],
        }]))
    );
}

#[test]
fn bounds_rows_fields_and_unicode_text() {
    let members = vec!["雪".repeat(DISPLAY_CELL_CHARS + 2); DISPLAY_ROWS + 1];
    let Some(KvCollectionPreview::Set(rows)) =
        display_rows(Collection::Set, &json!({"members":members}))
    else {
        panic!("expected a typed set preview");
    };
    assert_eq!(rows.len(), DISPLAY_ROWS);
    assert!(rows
        .iter()
        .all(|row| row.chars().count() == DISPLAY_CELL_CHARS + 1 && row.ends_with('…')));

    let fields: serde_json::Map<String, Value> = (0..=DISPLAY_FIELDS)
        .map(|n| (format!("field{n}"), json!("value")))
        .collect();
    let Some(KvCollectionPreview::Stream(rows)) = display_rows(
        Collection::Stream,
        &json!({"entries":[{"id":"42-1","fields":fields}]}),
    ) else {
        panic!("expected a typed stream preview");
    };
    assert_eq!(rows[0].fields.len(), DISPLAY_FIELDS);
}

#[test]
fn distinguishes_empty_from_missing_and_malformed() {
    assert_eq!(
        display_rows(Collection::List, &json!({"items":[]})),
        Some(KvCollectionPreview::List(vec![]))
    );
    assert_eq!(display_rows(Collection::List, &json!({})), None);
    assert_eq!(display_rows(Collection::List, &json!({"items":[42]})), None);
    assert_eq!(
        display_rows(
            Collection::SortedSet,
            &json!({"members":[{"member":"one","score":null}]})
        ),
        None
    );
    assert_eq!(
        display_rows(
            Collection::Stream,
            &json!({"entries":[{"id":"42-1","fields":{"x":0}}]})
        ),
        None
    );
    assert_eq!(
        display_rows(Collection::Document, &json!({"items":[]})),
        None
    );
}
