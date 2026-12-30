//! Bounded native views and guarded edits for aggregate values.
use super::ENGINE;
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_driver_bundle::key_value::{
    replies::{self, Collection},
    requests as kv,
};
use datazen_ui_api::native_kv::{
    KvCollectionPreview, KvListPage, KvStreamPreviewRow, KV_LIST_MAX_OFFSET, KV_LIST_PAGE_SIZE,
};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

use super::{call, clip, editable, KvCollectionEdit};

type CollectionEdits = Vec<(String, KvCollectionEdit, String)>;

pub(super) async fn preview(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    kind: Collection,
) -> Result<(String, CollectionEdits, Option<KvCollectionPreview>, bool), String> {
    let request = kind.request(db, key, KV_LIST_PAGE_SIZE);
    let mut data = call(driver, handle, request).await?;
    let list_has_next =
        kind == Collection::List && replies::trim_list(&mut data, KV_LIST_PAGE_SIZE);
    let typed = display_rows(kind, &data);
    use KvCollectionEdit as Edit;
    let mut edits = Vec::new();
    let empty_input = |label: String, target| (label, target, String::new());
    let mut summary = &data;
    let rows = kind
        .rows(&data)
        .unwrap_or_default()
        .iter()
        .take(DISPLAY_ROWS);
    match kind {
        Collection::List => {
            let first = rows.clone().next().and_then(editable_text);
            for (i, item) in rows.enumerate() {
                if let Some(value) = editable_text(item) {
                    edits.push((format!("Edit index {i}"), Edit::ListIndex(i), value.into()));
                }
            }
            edits.push(empty_input("Append list item".into(), Edit::ListAppend));
            if let Some(first) = first {
                edits.push(empty_input(
                    format!("Remove list head {} (type REMOVE)", clip(first)),
                    Edit::ListRemoveHead(first.into()),
                ));
            }
        }
        Collection::Set => {
            edits.push(empty_input("Add member".into(), Edit::SetAdd));
            for member in rows.filter_map(editable_text) {
                edits.push(empty_input(
                    format!("Remove Set member {} (type REMOVE)", clip(member)),
                    Edit::SetRemove(member.into()),
                ));
            }
        }
        Collection::SortedSet => {
            let members = rows.filter_map(|item| {
                let (member, score) = replies::scored_member(item)?;
                let score = score.as_f64()?;
                (editable(member) && score.is_finite()).then_some((member, score))
            });
            // Keep the score edits ahead of the removals.
            for (member, score) in members.clone() {
                edits.push((
                    format!("Edit score: {}", clip(member)),
                    Edit::SortedSetScore(member.into()),
                    score.to_string(),
                ));
            }
            for (member, score) in members {
                edits.push(empty_input(
                    format!("Remove ZSet member {} (type REMOVE)", clip(member)),
                    Edit::SortedSetRemove {
                        member: member.into(),
                        score: score.to_string(),
                    },
                ));
            }
            edits.push(empty_input(
                "Add member as member=score".into(),
                Edit::SortedSetAdd,
            ));
        }
        Collection::Stream => {
            edits.push(empty_input("Append field=value".into(), Edit::StreamAppend))
        }
        Collection::Document => {
            let (document, raw) = replies::document(&data);
            summary = document;
            if let Some(value) = raw.filter(|value| editable(value)) {
                edits.push(("Edit JSON document".into(), Edit::JsonRoot, value.into()));
            }
        }
    }
    Ok((
        clip(&serde_json::to_string_pretty(summary).unwrap_or_default()),
        edits,
        typed,
        list_has_next,
    ))
}

fn editable_text(item: &Value) -> Option<&str> {
    item.as_str().filter(|value| editable(value))
}

fn list_stop(offset: usize) -> Option<usize> {
    if offset == 0 || offset > KV_LIST_MAX_OFFSET || offset % KV_LIST_PAGE_SIZE != 0 {
        return None;
    }
    offset.checked_add(KV_LIST_PAGE_SIZE)
}

fn list_response(data: &Value, offset: usize) -> Option<KvListPage> {
    let (items, more) = replies::list_page(data, KV_LIST_PAGE_SIZE)?;
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, item)| Some((offset.checked_add(index)?, display_cell(item.as_str()?))))
        .collect::<Option<Vec<_>>>()?;
    Some(KvListPage {
        offset,
        rows,
        has_next: offset < KV_LIST_MAX_OFFSET && more,
    })
}

pub(super) async fn list_page(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    offset: usize,
) -> Result<KvListPage, String> {
    let stop = list_stop(offset)
        .ok_or_else(|| format!("{ENGINE} List page is outside the browsing limit."))?;
    let data = call(driver, handle, kv::list_range(db, key, offset, stop)).await?;
    list_response(&data, offset).ok_or_else(|| format!("{ENGINE} returned an invalid List page."))
}

// SCAN COUNT is a hint; the presentation budget still applies even when
// the provider returns more than requested. Do not use these rows for writes.
pub(super) const DISPLAY_ROWS: usize = 16;
const DISPLAY_FIELDS: usize = 16;
const DISPLAY_CELL_CHARS: usize = 128;

pub(super) fn display_cell(value: &str) -> String {
    super::clip_chars(value, DISPLAY_CELL_CHARS, "…")
}

fn display_rows(kind: Collection, data: &Value) -> Option<KvCollectionPreview> {
    use KvCollectionPreview::{List, Set, Stream, ZSet};
    let rows = kind.rows(data)?.iter().take(DISPLAY_ROWS);
    // A present empty array is a legitimate empty preview. Malformed rows
    // are not silently omitted or coerced: keep the prior summary instead.
    Some(match kind {
        Collection::List => List(
            rows.enumerate()
                .map(|(index, row)| Some((index, display_cell(row.as_str()?))))
                .collect::<Option<Vec<_>>>()?,
        ),
        Collection::Set => Set(rows
            .map(|row| Some(display_cell(row.as_str()?)))
            .collect::<Option<Vec<_>>>()?),
        Collection::SortedSet => ZSet(
            rows.map(|row| {
                let (member, score) = replies::scored_member(row)?;
                Some((display_cell(member), score.to_string()))
            })
            .collect::<Option<Vec<_>>>()?,
        ),
        Collection::Stream => Stream(
            rows.map(|row| {
                let (id, fields) = replies::stream_entry(row, DISPLAY_FIELDS, display_cell)?;
                Some(KvStreamPreviewRow { id, fields })
            })
            .collect::<Option<Vec<_>>>()?,
        ),
        Collection::Document => return None,
    })
}

pub(super) fn edit_args(
    db: u32,
    key: &str,
    target: &KvCollectionEdit,
    expected: &str,
    value: &str,
) -> Result<kv::Request, String> {
    Ok(match target {
        KvCollectionEdit::ListIndex(index) if *index < KV_LIST_PAGE_SIZE => {
            kv::replace_list_item(db, key, *index, expected, value)
        }
        KvCollectionEdit::HashRemove { field, previous }
            if value == "REMOVE" && editable(field) && editable(previous) =>
        {
            kv::remove_hash_field(db, key, field, previous)
        }
        KvCollectionEdit::ListRemoveHead(previous) if value == "REMOVE" && editable(previous) => {
            kv::remove_list_head(db, key, previous)
        }
        KvCollectionEdit::SetRemove(member) if value == "REMOVE" && editable(member) => {
            kv::remove_member(db, key, member)
        }
        KvCollectionEdit::SortedSetRemove { member, score }
            if value == "REMOVE"
                && editable(member)
                && score.parse::<f64>().is_ok_and(f64::is_finite) =>
        {
            kv::remove_scored_member(db, key, member, score)
        }
        KvCollectionEdit::HashRemove { .. }
        | KvCollectionEdit::ListRemoveHead(_)
        | KvCollectionEdit::SetRemove(_)
        | KvCollectionEdit::SortedSetRemove { .. } => {
            return Err("Type REMOVE to confirm this entry.".into());
        }
        KvCollectionEdit::ListAppend => kv::append_list(db, key, value),
        KvCollectionEdit::HashAdd => {
            let (field, value) = value
                .split_once('=')
                .filter(|(f, _)| !f.is_empty())
                .ok_or("Enter a Hash field as field=value.")?;
            kv::create_hash_field(db, key, field, value)
        }
        KvCollectionEdit::SortedSetAdd => {
            let (member, score) = value
                .split_once('=')
                .filter(|(member, _)| !member.is_empty())
                .ok_or("Enter a sorted-set entry as member=score.")?;
            let score = score
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|score| score.is_finite())
                .ok_or("Enter a finite sorted-set score.")?;
            kv::add_scored_member(db, key, member, score)
        }
        KvCollectionEdit::SetAdd => kv::add_member(db, key, value),
        KvCollectionEdit::SortedSetScore(member) if editable(member) => {
            let score = value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("Enter a finite sorted-set score.")?;
            kv::replace_score(db, key, member, score, expected)
        }
        KvCollectionEdit::StreamAppend => {
            let (field, value) = value
                .split_once('=')
                .filter(|(f, _)| !f.is_empty())
                .ok_or("Enter a stream entry as field=value.")?;
            kv::append_stream_entry(db, key, field, value)
        }
        KvCollectionEdit::JsonRoot => {
            let _: Value =
                serde_json::from_str(value).map_err(|_| "Enter a valid JSON document.")?;
            kv::replace_document(db, key, expected, value)
        }
        _ => return Err(format!("Invalid existing {ENGINE} collection value.")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_collection_entries_require_exact_fields_and_finite_scores() {
        for value in ["", "member", "=2", "member=nan", "member=inf"] {
            assert!(edit_args(0, "z", &KvCollectionEdit::SortedSetAdd, "", value).is_err());
        }
        let (cmd, args) = edit_args(2, "z", &KvCollectionEdit::SortedSetAdd, "", "member=1.5")
            .unwrap()
            .into_parts();
        assert_eq!(cmd, "zset_add");
        assert_eq!(args["createMemberOnly"], true);
        assert_eq!(args["dbIndex"], 2);
        assert!(edit_args(0, "h", &KvCollectionEdit::HashAdd, "", "=value").is_err());
    }
}

#[cfg(test)]
mod display_rows_tests {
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
}
