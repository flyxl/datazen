
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rune::{TextEdit, Tx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueSearchMode {
    Contains,
    NotContains,
    Exact,
    Prefix,
    Suffix,
}

impl ValueSearchMode {
    crate::ui::choice_labels! {
        pub fn as_str;
        pub fn label_key;
        {
            Contains => ("contains", "valueSearch.mode.contains"),
            NotContains => ("notContains", "valueSearch.mode.notContains"),
            Exact => ("exact", "valueSearch.mode.exact"),
            Prefix => ("prefix", "valueSearch.mode.prefix"),
            Suffix => ("suffix", "valueSearch.mode.suffix"),
        }
    }
}

pub fn mode_from_str(value: &str) -> ValueSearchMode {
    match value {
        "notContains" => ValueSearchMode::NotContains,
        "exact" => ValueSearchMode::Exact,
        "prefix" => ValueSearchMode::Prefix,
        "suffix" => ValueSearchMode::Suffix,
        _ => ValueSearchMode::Contains,
    }
}

pub const MODES: [ValueSearchMode; 5] = [
    ValueSearchMode::Contains,
    ValueSearchMode::NotContains,
    ValueSearchMode::Exact,
    ValueSearchMode::Prefix,
    ValueSearchMode::Suffix,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeScope {
    Text,
    TextNumber,
    TextDatetime,
    TextNumberDatetime,
}

impl TypeScope {
    crate::ui::choice_labels! {
        pub fn as_str;
        pub fn label_key;
        {
            Text => ("text", "valueSearch.types.text"),
            TextNumber => ("text+number", "valueSearch.types.textNumber"),
            TextDatetime => ("text+datetime", "valueSearch.types.textDatetime"),
            TextNumberDatetime => ("text+number+datetime", "valueSearch.types.textNumberDatetime"),
        }
    }
}

pub fn type_scope_from_str(value: &str) -> TypeScope {
    match value {
        "text+number" => TypeScope::TextNumber,
        "text+datetime" => TypeScope::TextDatetime,
        "text+number+datetime" => TypeScope::TextNumberDatetime,
        _ => TypeScope::Text,
    }
}

pub fn type_scopes_for_driver(driver: Option<&str>) -> Vec<TypeScope> {
    let extra = matches!(driver, Some("mysql") | Some("mariadb") | Some("sqlite"));
    let mut scopes = vec![TypeScope::Text];
    if extra {
        scopes.push(TypeScope::TextNumber);
        scopes.push(TypeScope::TextDatetime);
        scopes.push(TypeScope::TextNumberDatetime);
    }
    scopes
}

pub fn cell_types_for_scope(scope: TypeScope) -> BTreeSet<&'static str> {
    let mut types = BTreeSet::from(["string", "enum", "text", "char", "varchar"]);
    match scope {
        TypeScope::TextNumber | TypeScope::TextNumberDatetime => {
            types.insert("number");
        }
        _ => {}
    }
    match scope {
        TypeScope::TextDatetime | TypeScope::TextNumberDatetime => {
            for cell in ["date", "time", "datetime"] {
                types.insert(cell);
            }
        }
        _ => {}
    }
    types
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope {
    All,
    Selected,
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum SearchStatus {
        #[default]
        Idle => "valueSearch.status.idle",
        Running => "valueSearch.status.running",
        Paused => "valueSearch.status.paused",
        Done => "valueSearch.status.done",
        Cancelled => "valueSearch.status.cancelled",
    }
    pub fn status_key;
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchTarget {
    pub table: String,
    pub schema: Option<String>,
}

pub fn target_key(target: &SearchTarget) -> String {
    match target.schema.as_deref() {
        Some(schema) if !schema.is_empty() => format!("{schema}.{}", target.table),
        _ => target.table.clone(),
    }
}

pub(super) fn target_widget_key(schema: Option<&str>, table: &str) -> String {
    fn simple(value: &str) -> bool {
        !value.is_empty()
            && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }
    if simple(table) && schema.is_none_or(simple) {
        return schema.map_or_else(|| table.to_owned(), |schema| format!("{schema}.{table}"));
    }
    fn append_hex(key: &mut String, value: &str) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in value.bytes() {
            key.push(HEX[(byte >> 4) as usize] as char);
            key.push(HEX[(byte & 15) as usize] as char);
        }
    }
    let mut key = match schema {
        Some(schema) => {
            let mut key = String::from("~s");
            append_hex(&mut key, schema);
            key
        }
        None => String::from("~n"),
    };
    key.push('-');
    append_hex(&mut key, table);
    key
}

#[derive(Clone, Debug)]
pub struct TableVm {
    pub name: String,
    pub schema: Option<String>,
    pub table_type: String,
}

pub fn value_search_targets(tables: &[TableVm]) -> Vec<SearchTarget> {
    tables
        .iter()
        .filter(|table| table.table_type == "table")
        .map(|table| SearchTarget {
            table: table.name.clone(),
            schema: table.schema.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResult {
    pub table: String,
    pub schema: Option<String>,
    pub matches: Option<i64>,
    pub columns: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchProgress {
    pub status: SearchStatus,
    pub completed: usize,
    pub total: usize,
    pub current: Option<String>,
    pub results: Vec<SearchResult>,
    pub elapsed_ms: Option<u64>,
}

pub fn with_hits(results: &[SearchResult]) -> Vec<SearchResult> {
    let mut hits: Vec<SearchResult> = results
        .iter()
        .filter(|result| result.matches.is_some_and(|count| count > 0))
        .cloned()
        .collect();
    hits.sort_by(|a, b| b.matches.unwrap_or(0).cmp(&a.matches.unwrap_or(0)));
    hits
}

pub fn rank_tables(results: &[SearchResult], limit: usize) -> Vec<SearchResult> {
    with_hits(results).into_iter().take(limit).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocateIntent {
    pub table: String,
    pub schema: Option<String>,
    pub database: String,
    pub value: String,
    pub mode: ValueSearchMode,
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartRequest {
    pub db_session_id: String,
    pub database: String,
    pub targets: Vec<SearchTarget>,
    pub value: String,
    pub mode: ValueSearchMode,
    pub cell_types: BTreeSet<&'static str>,
}

crate::state_macros::state_with_defaults! {
    pub struct ValueSearchHostPort<S> {
        pub on_close: Option<Rc<dyn Fn(&mut S, &mut Tx) + 'static>>,
        pub on_start: Option<Rc<dyn Fn(&mut S, StartRequest) + 'static>>,
        pub on_pause: Option<Rc<dyn Fn(&mut S) + 'static>>,
        pub on_resume: Option<Rc<dyn Fn(&mut S) + 'static>>,
        pub on_cancel: Option<Rc<dyn Fn(&mut S) + 'static>>,
        pub on_locate: Option<Rc<dyn Fn(&mut S, LocateIntent) + 'static>>,
        pub on_mode: Option<Rc<dyn Fn(&mut S, ValueSearchMode) + 'static>>,
        pub on_scope: Option<Rc<dyn Fn(&mut S, SearchScope) + 'static>>,
        pub on_type_scope: Option<Rc<dyn Fn(&mut S, TypeScope) + 'static>>,
        pub on_toggle_target: Option<Rc<dyn Fn(&mut S, SearchTarget) + 'static>>,
        pub on_toggle_summary: Option<Rc<dyn Fn(&mut S, bool) + 'static>>,
        pub value_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
        pub picker_filter_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
        pub select_open: Option<Rc<dyn for<'b> Fn(&'b mut S, &str) -> &'b mut bool + 'static>>,
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct ValueSearchVm {
        pub open: bool,
        pub db_session_id: String,
        pub database: String,
        pub driver_type: Option<String>,
        pub tables: Vec<TableVm>,
        pub value: TextEdit = TextEdit::new(String::new()),
        pub mode: ValueSearchMode = ValueSearchMode::Contains,
        pub scope: SearchScope = SearchScope::All,
        pub selected_keys: BTreeSet<SearchTarget> = BTreeSet::new(),
        pub picker_filter: TextEdit = TextEdit::new(String::new()),
        pub type_scope: TypeScope = TypeScope::Text,
        pub progress: Option<SearchProgress>,
        pub last_run: Option<(String, ValueSearchMode)>,
        pub select_open_values: BTreeMap<String, bool> = BTreeMap::new(),
        pub zero_expanded: bool,
        pub errors_expanded: bool,
    }
}

pub fn is_busy(progress: Option<&SearchProgress>) -> bool {
    matches!(
        progress.map(|p| p.status),
        Some(SearchStatus::Running) | Some(SearchStatus::Paused)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_search_widget_identity_is_injective_for_raw_pairs() {
        assert_eq!(target_widget_key(Some("sales"), "orders"), "sales.orders");
        assert_eq!(target_widget_key(None, "orders"), "orders");
        assert_eq!(target_widget_key(Some("rune.qa"), "item"), "~s72756e652e7161-6974656d");
        assert_eq!(target_widget_key(Some("rune"), "qa.item"), "~s72756e65-71612e6974656d");
        let names = ["", "a", "a-b", "a.b", "b.c", "~n-61", "a#dup1", "a/b", "雪", "a\"b", "a\\b"];
        let mut keys = BTreeSet::new();
        for schema in std::iter::once(None).chain(names.iter().copied().map(Some)) {
            for table in names {
                assert!(keys.insert(target_widget_key(schema, table)), "collision for {schema:?}/{table:?}");
            }
        }
        assert_eq!(keys.len(), (names.len() + 1) * names.len());
    }
}
