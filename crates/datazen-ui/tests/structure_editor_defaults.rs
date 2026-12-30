//! T085: real assertions for the remaining `lib/structureEditor` `.ts`
//! ports — `draftIds` and `draftDefaults`. Pure value logic:
//! no Rune tree, no `AppState`, no IPC. Every field/branch comes from the React
//! sources and their vitest suite; assertions carry failure text so a revert is
//! diagnosable without re-reading the port.

use std::collections::HashSet;

use datazen_ui::structure_editor::{
    draft_defaults::{default_create_columns, empty_column_draft, empty_index_draft},
    draft_ids::{new_column_id, new_index_id},
    StructureEditorUiConfig,
};

// --- fixtures -------------------------------------------------------------

fn ui_config(default_type: &str) -> StructureEditorUiConfig {
    StructureEditorUiConfig {
        enabled: Some(true),
        default_column_type: default_type.to_owned(),
    }
}

// --- draftIds -------------------------------------------------------------

#[test]
fn ids_keep_the_react_prefix_and_six_character_base36_suffix() {
    // React: `col_${Math.random().toString(36).slice(2, 8)}` — prefix + 6 chars.
    for id in [new_column_id(), new_column_id(), new_index_id(), new_index_id()] {
        let is_column = id.starts_with("col_");
        let is_index = id.starts_with("idx_");
        assert!(
            is_column || is_index,
            "id {id:?} lost its col_/idx_ prefix"
        );
        let suffix = &id[4..];
        assert_eq!(suffix.len(), 6, "id {id:?} suffix must be 6 chars");
        assert_eq!(id.len(), 10, "id {id:?} must be prefix + 6 chars");
        assert!(
            suffix.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'z').contains(&b)),
            "id {id:?} suffix left the JS base-36 alphabet"
        );
    }
}

#[test]
fn ids_are_unique_across_both_generators() {
    let mut ids = HashSet::new();
    for _ in 0..100 {
        ids.insert(new_column_id());
        ids.insert(new_index_id());
    }
    assert_eq!(
        ids.len(),
        200,
        "draft ids must not collide across calls (counter adaptation)"
    );
}

// --- draftDefaults --------------------------------------------------------

#[test]
fn empty_column_draft_pins_every_react_field() {
    let draft = empty_column_draft("varchar(255)");

    assert!(
        draft.id.starts_with("col_"),
        "emptyColumnDraft must mint a column id, got {:?}",
        draft.id
    );
    assert_eq!(draft.name, "", "emptyColumnDraft.name must be ''");
    assert_eq!(
        draft.data_type, "varchar(255)",
        "emptyColumnDraft.dataType must be the caller's default type"
    );
    assert!(
        draft.nullable,
        "emptyColumnDraft.nullable must be true (React: nullable: true)"
    );
    assert_eq!(draft.default_value, None, "defaultValue must be null");
    assert_eq!(draft.comment, None, "comment must be null");
    assert!(
        !draft.is_primary_key,
        "isPrimaryKey must be false, not inherited from the seed draft"
    );
    assert!(!draft.is_auto_increment, "isAutoIncrement must be false");
    assert!(!draft.is_unique, "isUnique must be false");
}

#[test]
fn empty_index_draft_pins_every_react_field() {
    let draft = empty_index_draft("btree");

    assert!(
        draft.id.starts_with("idx_"),
        "emptyIndexDraft must mint an index id, got {:?}",
        draft.id
    );
    assert_eq!(draft.name, "", "emptyIndexDraft.name must be ''");
    assert!(
        draft.columns.is_empty(),
        "emptyIndexDraft.columns must be []"
    );
    assert!(!draft.is_unique, "isUnique must be false");
    assert!(!draft.is_primary, "isPrimary must be false");
    assert_eq!(
        draft.index_type.as_deref(),
        Some("btree"),
        "indexType must equal the default method (React: indexType: defaultMethod)"
    );
    assert_eq!(draft.include_columns, None, "includeColumns must be absent");
    assert_eq!(draft.filter, None, "filter must be null");
    assert_eq!(draft.comment, None, "comment must be null");
}

#[test]
fn default_create_columns_seeds_exactly_two_columns() {
    let columns = default_create_columns(&ui_config("int"));

    assert_eq!(columns.len(), 2, "defaultCreateColumns must return 2 drafts");
    let first = &columns[0];
    assert_eq!(first.name, "id", "the first seeded column must be named id");
    assert!(
        !first.nullable,
        "the id column must be NOT NULL (React: nullable: false)"
    );
    assert!(
        first.is_primary_key,
        "the id column must be a primary key (React: isPrimaryKey: true)"
    );
    assert_eq!(first.data_type, "int", "seed type must come from uiConfig");
    assert_eq!(first.default_value, None, "seed defaultValue must stay null");
    assert!(!first.is_auto_increment, "seed isAutoIncrement must stay false");
    assert!(!first.is_unique, "seed isUnique must stay false");

    let second = &columns[1];
    assert_eq!(second.name, "", "the second seeded column must be blank");
    assert!(
        second.nullable,
        "the second seeded column must stay nullable"
    );
    assert!(
        !second.is_primary_key,
        "only the first seeded column is a primary key"
    );
    assert_eq!(second.data_type, "int", "second seed type must come from uiConfig");
    assert_ne!(first.id, second.id, "two drafts must not share an id");
}
