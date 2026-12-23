//! Bounded native views and guarded edits for aggregate values.
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvCollectionPreview, KvListPage, KvStreamPreviewRow, KV_LIST_MAX_OFFSET, KV_LIST_PAGE_SIZE,
};
use serde_json::{json, Value};

use super::{call, clip, editable, KvCollectionEdit};

type CollectionEdits = Vec<(String, KvCollectionEdit, String)>;

pub(super) async fn preview(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    kind: &str,
) -> Result<(String, CollectionEdits, Option<KvCollectionPreview>, bool), String> {
    let (command, args) = match kind {
        "list" => (
            "list_range",
            json!({"dbIndex":db,"key":key,"start":0,"stop":KV_LIST_PAGE_SIZE}),
        ),
        "set" => (
            "set_scan",
            json!({"dbIndex":db,"key":key,"cursor":0,"count":16}),
        ),
        "zset" => (
            "zset_scan",
            json!({"dbIndex":db,"key":key,"cursor":0,"count":16}),
        ),
        "stream" => (
            "xrange",
            json!({"dbIndex":db,"key":key,"start":"-","end":"+","count":16}),
        ),
        "ReJSON-RL" => (
            "json_get",
            json!({"dbIndex":db,"key":key,"path":"$","raw":true}),
        ),
        _ => return Err("Unexpected Redis value type.".into()),
    };
    let mut data = call(driver, handle, command, args).await?;
    // The extra LRANGE item is navigation evidence only. Never include it
    // in the displayed summary, the typed rows, or the edit choices.
    let list_has_next = kind == "list" && list_response(&data, 0).is_some_and(|page| page.has_next);
    if kind == "list" {
        if let Some(items) = data.get_mut("items").and_then(Value::as_array_mut) {
            items.truncate(KV_LIST_PAGE_SIZE);
        }
    }
    let typed = display_rows(kind, &data);
    let mut edits = Vec::new();
    match kind {
        "list" => {
            if let Some(items) = data["items"].as_array() {
                for (i, item) in items.iter().take(16).enumerate() {
                    if let Some(value) = item.as_str().filter(|v| editable(v)) {
                        edits.push((
                            format!("Edit index {i}"),
                            KvCollectionEdit::ListIndex(i),
                            value.into(),
                        ));
                    }
                }
            }
            edits.push((
                "Append list item".into(),
                KvCollectionEdit::ListAppend,
                String::new(),
            ));
            if let Some(first) = data["items"]
                .get(0)
                .and_then(Value::as_str)
                .filter(|v| editable(v))
            {
                edits.push((
                    format!("Remove list head {} (type REMOVE)", clip(first)),
                    KvCollectionEdit::ListRemoveHead(first.into()),
                    String::new(),
                ));
            }
        }
        "set" => {
            edits.push(("Add member".into(), KvCollectionEdit::SetAdd, String::new()));
            for member in data["members"].as_array().into_iter().flatten().take(16) {
                if let Some(member) = member.as_str().filter(|v| editable(v)) {
                    edits.push((
                        format!("Remove Set member {} (type REMOVE)", clip(member)),
                        KvCollectionEdit::SetRemove(member.into()),
                        String::new(),
                    ));
                }
            }
        }
        "zset" => {
            if let Some(items) = data["members"].as_array() {
                for item in items.iter().take(16) {
                    if let (Some(member), Some(score)) =
                        (item["member"].as_str(), item["score"].as_f64())
                    {
                        if editable(member) && score.is_finite() {
                            edits.push((
                                format!("Edit score: {}", clip(member)),
                                KvCollectionEdit::SortedSetScore(member.into()),
                                score.to_string(),
                            ));
                        }
                    }
                }
            }
            for item in data["members"].as_array().into_iter().flatten().take(16) {
                if let (Some(member), Some(score)) =
                    (item["member"].as_str(), item["score"].as_f64())
                {
                    if editable(member) && score.is_finite() {
                        edits.push((
                            format!("Remove ZSet member {} (type REMOVE)", clip(member)),
                            KvCollectionEdit::SortedSetRemove {
                                member: member.into(),
                                score: score.to_string(),
                            },
                            String::new(),
                        ));
                    }
                }
            }
            edits.push((
                "Add member as member=score".into(),
                KvCollectionEdit::SortedSetAdd,
                String::new(),
            ));
        }
        "stream" => edits.push((
            "Append field=value".into(),
            KvCollectionEdit::StreamAppend,
            String::new(),
        )),
        "ReJSON-RL" => {
            if let Some(value) = data["rawText"].as_str().filter(|v| editable(v)) {
                edits.push((
                    "Edit JSON document".into(),
                    KvCollectionEdit::JsonRoot,
                    value.into(),
                ));
            }
            data = data["value"].take();
        }
        _ => {}
    }
    Ok((
        clip(&serde_json::to_string_pretty(&data).unwrap_or_default()),
        edits,
        typed,
        list_has_next,
    ))
}

fn list_stop(offset: usize) -> Option<usize> {
    if offset == 0 || offset > KV_LIST_MAX_OFFSET || offset % KV_LIST_PAGE_SIZE != 0 {
        return None;
    }
    offset.checked_add(KV_LIST_PAGE_SIZE)
}

fn list_response(data: &Value, offset: usize) -> Option<KvListPage> {
    let items = data.get("items")?.as_array()?;
    if items.len() > KV_LIST_PAGE_SIZE + 1 || items.iter().any(|value| !value.is_string()) {
        return None;
    }
    let rows = items
        .iter()
        .take(KV_LIST_PAGE_SIZE)
        .enumerate()
        .map(|(index, item)| Some((offset.checked_add(index)?, display_cell(item.as_str()?))))
        .collect::<Option<Vec<_>>>()?;
    Some(KvListPage {
        offset,
        rows,
        has_next: offset < KV_LIST_MAX_OFFSET && items.len() == KV_LIST_PAGE_SIZE + 1,
    })
}

pub(super) async fn list_page(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    offset: usize,
) -> Result<KvListPage, String> {
    let stop = list_stop(offset).ok_or("Redis List page is outside the browsing limit.")?;
    let data = call(
        driver,
        handle,
        "list_range",
        json!({"dbIndex": db, "key": key, "start": offset, "stop": stop}),
    )
    .await?;
    list_response(&data, offset).ok_or_else(|| "Redis returned an invalid List page.".into())
}

// SCAN COUNT is a hint; the presentation budget still applies even when
// Redis returns more than requested. Do not use these rows for writes.
const DISPLAY_ROWS: usize = 16;
const DISPLAY_FIELDS: usize = 16;
const DISPLAY_CELL_CHARS: usize = 128;

fn display_cell(value: &str) -> String {
    let mut chars = value.chars();
    let mut text: String = chars.by_ref().take(DISPLAY_CELL_CHARS).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

fn display_rows(kind: &str, data: &Value) -> Option<KvCollectionPreview> {
    use KvCollectionPreview::{List, Set, Stream, ZSet};
    let name = match kind {
        "list" => "items",
        "set" | "zset" => "members",
        "stream" => "entries",
        _ => return None,
    };
    let rows = data.get(name)?.as_array()?.iter().take(DISPLAY_ROWS);
    // A present empty array is a legitimate empty preview. Malformed rows
    // are not silently omitted or coerced: keep the prior summary instead.
    Some(match kind {
        "list" => List(
            rows.enumerate()
                .map(|(index, row)| Some((index, display_cell(row.as_str()?))))
                .collect::<Option<Vec<_>>>()?,
        ),
        "set" => Set(rows
            .map(|row| Some(display_cell(row.as_str()?)))
            .collect::<Option<Vec<_>>>()?),
        "zset" => ZSet(
            rows.map(|row| {
                let member = display_cell(row.get("member")?.as_str()?);
                let score = row.get("score")?.as_number()?.to_string();
                Some((member, score))
            })
            .collect::<Option<Vec<_>>>()?,
        ),
        "stream" => Stream(
            rows.map(|row| {
                let id = display_cell(row.get("id")?.as_str()?);
                let fields = row
                    .get("fields")?
                    .as_object()?
                    .iter()
                    .take(DISPLAY_FIELDS)
                    .map(|(name, value)| Some((display_cell(name), display_cell(value.as_str()?))))
                    .collect::<Option<Vec<_>>>()?;
                Some(KvStreamPreviewRow { id, fields })
            })
            .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    })
}

pub(super) fn edit_args(
    db: u32,
    key: &str,
    target: &KvCollectionEdit,
    expected: &str,
    value: &str,
) -> Result<(&'static str, Value), String> {
    Ok(match target {
        KvCollectionEdit::ListIndex(index) if *index < 16 => (
            "list_set",
            json!({"dbIndex":db,"key":key,"index":index,"expectedValue":expected,"value":value}),
        ),
        KvCollectionEdit::HashRemove { field, previous }
            if value == "REMOVE" && editable(field) && editable(previous) =>
        {
            (
                "hash_del",
                json!({"dbIndex":db,"key":key,"fields":[field],"guardedField":field,"expectedValue":previous}),
            )
        }
        KvCollectionEdit::ListRemoveHead(previous) if value == "REMOVE" && editable(previous) => (
            "list_pop",
            json!({"dbIndex":db,"key":key,"side":"left","expectedHead":previous}),
        ),
        KvCollectionEdit::SetRemove(member) if value == "REMOVE" && editable(member) => (
            "set_remove",
            json!({"dbIndex":db,"key":key,"members":[member],"guardedMember":member}),
        ),
        KvCollectionEdit::SortedSetRemove { member, score }
            if value == "REMOVE"
                && editable(member)
                && score.parse::<f64>().is_ok_and(f64::is_finite) =>
        {
            (
                "zset_remove",
                json!({"dbIndex":db,"key":key,"members":[member],"guardedMember":member,"expectedScore":score}),
            )
        }
        KvCollectionEdit::HashRemove { .. }
        | KvCollectionEdit::ListRemoveHead(_)
        | KvCollectionEdit::SetRemove(_)
        | KvCollectionEdit::SortedSetRemove { .. } => {
            return Err("Type REMOVE to confirm this entry.".into());
        }
        KvCollectionEdit::ListAppend => (
            "list_push",
            json!({"dbIndex":db,"key":key,"appendExistingOnly":true,"appendValue":value,"side":"right","values":[value]}),
        ),
        KvCollectionEdit::HashAdd => {
            let (field, value) = value
                .split_once('=')
                .filter(|(f, _)| !f.is_empty())
                .ok_or("Enter a Hash field as field=value.")?;
            (
                "hash_set",
                json!({"dbIndex":db,"key":key,"createFieldOnly":true,"field":field,"value":value}),
            )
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
            (
                "zset_add",
                json!({"dbIndex":db,"key":key,"createMemberOnly":true,"existingMember":member,
                    "newScore":score.to_string(),"members":[{"member":member,"score":score}]}),
            )
        }
        KvCollectionEdit::SetAdd => (
            "set_add",
            json!({"dbIndex":db,"key":key,"members":[value],"existingMember":value}),
        ),
        KvCollectionEdit::SortedSetScore(member) if editable(member) => {
            let score = value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("Enter a finite sorted-set score.")?;
            (
                "zset_add",
                json!({"dbIndex":db,"key":key,"members":[{"member":member,"score":score}],
                "expectedScore":expected,"existingMember":member,"newScore":score.to_string()}),
            )
        }
        KvCollectionEdit::StreamAppend => {
            let (field, value) = value
                .split_once('=')
                .filter(|(f, _)| !f.is_empty())
                .ok_or("Enter a stream entry as field=value.")?;
            (
                "xadd",
                json!({"dbIndex":db,"key":key,"fields":{(field):value},"existingField":field,"fieldValue":value}),
            )
        }
        KvCollectionEdit::JsonRoot => {
            let _: Value =
                serde_json::from_str(value).map_err(|_| "Enter a valid JSON document.")?;
            (
                "json_set",
                json!({"dbIndex":db,"key":key,"path":"$","expectedDocument":expected,"value":value}),
            )
        }
        _ => return Err("Invalid existing Redis collection value.".into()),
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
        let (cmd, args) =
            edit_args(2, "z", &KvCollectionEdit::SortedSetAdd, "", "member=1.5").unwrap();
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
            display_rows("list", &json!({"items":["alpha","beta"]})),
            Some(KvCollectionPreview::List(vec![
                (0, "alpha".into()),
                (1, "beta".into())
            ]))
        );
        assert_eq!(
            display_rows("set", &json!({"members":["雪"],"cursor":39})),
            Some(KvCollectionPreview::Set(vec!["雪".into()]))
        );
        assert_eq!(
            display_rows("zset", &json!({"members":[{"member":"one","score":-4.25}]})),
            Some(KvCollectionPreview::ZSet(vec![(
                "one".into(),
                "-4.25".into()
            )]))
        );
        assert_eq!(
            display_rows(
                "stream",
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
        let Some(KvCollectionPreview::Set(rows)) = display_rows("set", &json!({"members":members}))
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
            "stream",
            &json!({"entries":[{"id":"42-1","fields":fields}]}),
        ) else {
            panic!("expected a typed stream preview");
        };
        assert_eq!(rows[0].fields.len(), DISPLAY_FIELDS);
    }

    #[test]
    fn distinguishes_empty_from_missing_and_malformed() {
        assert_eq!(
            display_rows("list", &json!({"items":[]})),
            Some(KvCollectionPreview::List(vec![]))
        );
        assert_eq!(display_rows("list", &json!({})), None);
        assert_eq!(display_rows("list", &json!({"items":[42]})), None);
        assert_eq!(
            display_rows("zset", &json!({"members":[{"member":"one","score":null}]})),
            None
        );
        assert_eq!(
            display_rows(
                "stream",
                &json!({"entries":[{"id":"42-1","fields":{"x":0}}]})
            ),
            None
        );
        assert_eq!(display_rows("ReJSON-RL", &json!({"items":[]})), None);
    }
}
