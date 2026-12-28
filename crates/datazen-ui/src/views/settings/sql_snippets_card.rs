//! Editor settings exchange, snippet drafts and deletion. The native list lives in snippet_add_live.

use serde_json::{json, Map, Value};

use crate::components::sql_editor::snippets::builtin::builtin_sql_snippets;
use crate::components::sql_editor::snippets::types::SqlSnippetItem;
use crate::hooks::confirm_dialog::{ConfirmDialogState, ConfirmOptionsVm};
use crate::i18n::t;
use crate::ui::confirm_dialog::ConfirmKind;
use crate::views::settings::snippet_edit_dialog::{SnippetEditDialogState, SnippetSaveError};

/// The `AppSettings` fields the card reads: the custom snippets plus
/// the whitelist fields the export copies (the `settings` prop —
/// the host syncs it from its store; every field is optional exactly
/// as the React `?` fields).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorSettingsExportInput {
    pub editor_font_size: Option<f64>,
    pub editor_font_family: Option<String>,
    /// `'unquoted' | 'always' | 'both'`.
    pub completion_quote_policy: Option<String>,
    pub completion_include_table_prefix: Option<bool>,
    /// `'default' | 'dbeaver' | 'navicat'`.
    pub keymap_preset: Option<String>,
    pub custom_keymap: Vec<(String, String)>,
    /// The format options ride the wire opaque (the value's own
    /// schema is the format engine's).
    pub sql_format_options: Option<Value>,
    /// `'current_statement' | 'entire_script' | 'largest_statement'
    /// | 'ask'`.
    pub sql_execution_strategy: Option<String>,
    /// `settings.sqlSnippets ?? []`.
    pub sql_snippets: Vec<SqlSnippetItem>,
}

/// `exportEditorSettings`: the safe whitelist export — the editor
/// block (only the fields the input carries, each absent when
/// unset), the snippets, `version: 1` and the host-stamped
/// `exportedAt`, pretty-printed the way `JSON.stringify(…, null, 2)`
/// prints. No credential, connection or driver field can appear:
/// the builder copies only the keys below.
pub fn export_editor_settings(input: &EditorSettingsExportInput, exported_at: &str) -> String {
    let mut editor = Map::new();
    if let Some(size) = input.editor_font_size {
        editor.insert("fontSize".to_owned(), json!(size));
    }
    if let Some(family) = &input.editor_font_family {
        editor.insert("fontFamily".to_owned(), json!(family));
    }
    if let Some(include) = input.completion_include_table_prefix {
        editor.insert("completionIncludeTablePrefix".to_owned(), json!(include));
    }
    if let Some(policy) = &input.completion_quote_policy {
        editor.insert("completionQuotePolicy".to_owned(), json!(policy));
    }
    if let Some(preset) = &input.keymap_preset {
        editor.insert("keymapPreset".to_owned(), json!(preset));
    }
    if !input.custom_keymap.is_empty() {
        // `Partial<Record<string, string>>` — a later pair wins the
        // key, the way the object literal's duplicate key would.
        let mut keymap = Map::new();
        for (action, shortcut) in &input.custom_keymap {
            keymap.insert(action.clone(), json!(shortcut));
        }
        editor.insert("customKeymap".to_owned(), Value::Object(keymap));
    }
    if let Some(options) = &input.sql_format_options {
        editor.insert("sqlFormatOptions".to_owned(), options.clone());
    }
    if let Some(strategy) = &input.sql_execution_strategy {
        editor.insert("sqlExecutionStrategy".to_owned(), json!(strategy));
    }

    let payload = json!({
        "version": 1,
        "exportedAt": exported_at,
        "editor": Value::Object(editor),
        "sqlSnippets": input.sql_snippets,
    });
    serde_json::to_string_pretty(&payload).unwrap_or_default()
}

/// `importEditorSettings`' failure sentences (React's `throw new
/// Error(…)` messages; the card's caller surfaces the generic
/// invalid status for every one of them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportEditorSettingsError {
    /// 'Invalid JSON format'.
    InvalidJson,
    /// 'Root must be an object'.
    RootNotObject,
}

/// The `Partial<AppSettings>` the import maps onto: only the safe
/// fields the JSON actually carried (absent stays `None` — "leaves
/// the current preference unchanged").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedEditorSettings {
    pub editor_font_size: Option<f64>,
    pub editor_font_family: Option<String>,
    pub completion_quote_policy: Option<String>,
    pub completion_include_table_prefix: Option<bool>,
    pub keymap_preset: Option<String>,
    /// The object rides opaque (React casts without checking the
    /// values; the host's coercion is its own).
    pub custom_keymap: Option<Map<String, Value>>,
    pub sql_format_options: Option<Value>,
    pub sql_execution_strategy: Option<String>,
    /// `None` when the JSON carried no `sqlSnippets` array.
    pub sql_snippets: Option<Vec<SqlSnippetItem>>,
}

/// `importEditorSettings`: validate and map only the safe
/// editor/snippet fields. Every field check is the React one: a
/// wrong-typed or out-of-vocabulary value is skipped (not an error);
/// only a broken parse or a non-object root refuses the whole read.
pub fn import_editor_settings(
    text: &str,
) -> Result<ImportedEditorSettings, ImportEditorSettingsError> {
    let parsed: Value = match serde_json::from_str(text) {
        Ok(parsed) => parsed,
        Err(_) => return Err(ImportEditorSettingsError::InvalidJson),
    };
    let Some(obj) = parsed.as_object() else {
        return Err(ImportEditorSettingsError::RootNotObject);
    };

    let mut result = ImportedEditorSettings::default();

    if let Some(ed) = obj
        .get("editor")
        .filter(|ed| ed.is_object())
        .and_then(Value::as_object)
    {
        if let Some(include) = ed
            .get("completionIncludeTablePrefix")
            .and_then(Value::as_bool)
        {
            result.completion_include_table_prefix = Some(include);
        }
        if let Some(size) = ed.get("fontSize").and_then(Value::as_f64) {
            result.editor_font_size = Some(size);
        }
        if let Some(family) = ed.get("fontFamily").and_then(Value::as_str) {
            result.editor_font_family = Some(family.to_owned());
        }
        if let Some(policy) = ed
            .get("completionQuotePolicy")
            .and_then(Value::as_str)
            .filter(|p| *p == "unquoted" || *p == "always" || *p == "both")
        {
            result.completion_quote_policy = Some(policy.to_owned());
        }
        if let Some(preset) = ed
            .get("keymapPreset")
            .and_then(Value::as_str)
            .filter(|p| *p == "default" || *p == "dbeaver" || *p == "navicat")
        {
            result.keymap_preset = Some(preset.to_owned());
        }
        if let Some(keymap) = ed
            .get("customKeymap")
            .filter(|m| m.is_object())
            .and_then(Value::as_object)
        {
            result.custom_keymap = Some(keymap.clone());
        }
        if let Some(options) = ed.get("sqlFormatOptions").filter(|o| o.is_object()) {
            result.sql_format_options = Some(options.clone());
        }
        if let Some(strategy) = ed
            .get("sqlExecutionStrategy")
            .and_then(Value::as_str)
            .filter(|s| {
                *s == "current_statement"
                    || *s == "entire_script"
                    || *s == "largest_statement"
                    || *s == "ask"
            })
        {
            result.sql_execution_strategy = Some(strategy.to_owned());
        }
    }

    if let Some(snippets) = obj.get("sqlSnippets").and_then(Value::as_array) {
        // The React filter checks id/prefix/template — a missing
        // `descriptionKey` still keeps the row (it lands as the
        // empty string here; React leaves `undefined`).
        result.sql_snippets = Some(
            snippets
                .iter()
                .filter_map(|item| {
                    let obj = item.as_object()?;
                    let id = obj.get("id").and_then(Value::as_str)?;
                    let prefix = obj.get("prefix").and_then(Value::as_str)?;
                    let template = obj.get("template").and_then(Value::as_str)?;
                    Some(SqlSnippetItem {
                        id: id.to_owned(),
                        prefix: prefix.to_owned(),
                        description_key: obj
                            .get("descriptionKey")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        template: template.to_owned(),
                    })
                })
                .collect(),
        );
    }

    Ok(result)
}

/// The card's state: the settings mirror, the dialog triple + the
/// T417 draft, the status line with its timer, and the delete
/// confirm.
#[derive(Clone)]
pub struct SqlSnippetsCardState {
    /// The `settings` prop's read side (the custom snippets + the
    /// export whitelist).
    pub settings: EditorSettingsExportInput,
    /// The T417 dialog's draft (its `open` is the triple's first
    /// field).
    pub dialog: SnippetEditDialogState,
    /// The snippet being edited or duplicated (`None` = an add).
    pub dialog_snippet: Option<SqlSnippetItem>,
    /// `isDuplicate` — the duplicate title and the fresh-id save.
    pub dialog_is_duplicate: bool,
    /// The status line (`None` = nothing to say).
    pub status_message: Option<String>,
    /// The live status timer's id (`None` = none armed).
    pub status_timer: Option<u32>,
    status_timer_next: u32,
    /// The `useConfirmDialog` state (the card is the hook's host).
    pub confirm: ConfirmDialogState,
    /// The id the pending delete confirm targets.
    pending_delete: Option<String>,
}

impl std::fmt::Debug for SqlSnippetsCardState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqlSnippetsCardState")
            .field("settings", &self.settings)
            .field("dialog", &self.dialog)
            .field("dialog_snippet", &self.dialog_snippet)
            .field("dialog_is_duplicate", &self.dialog_is_duplicate)
            .field("status_message", &self.status_message)
            .field("status_timer", &self.status_timer)
            .field("confirm_open", &self.confirm.is_open())
            .field("pending_delete", &self.pending_delete)
            .finish()
    }
}

impl SqlSnippetsCardState {
    /// The mount: the settings prop's first read
    /// (`sqlSnippets ?? []` rides the input).
    pub fn new(settings: &EditorSettingsExportInput) -> Self {
        Self {
            settings: settings.clone(),
            dialog: SnippetEditDialogState::new(),
            dialog_snippet: None,
            dialog_is_duplicate: false,
            status_message: None,
            status_timer: None,
            status_timer_next: 0,
            confirm: ConfirmDialogState::default(),
            pending_delete: None,
        }
    }

    /// The settings prop's next read (the store's change; the
    /// dialog state is independent of it).
    pub fn resync(&mut self, settings: &EditorSettingsExportInput) {
        self.settings = settings.clone();
    }

    /// `customSnippets` — `settings.sqlSnippets ?? []`.
    pub fn custom_snippets(&self) -> &[SqlSnippetItem] {
        &self.settings.sql_snippets
    }

    /// The Add button: `setDialogState({ open: true, snippet: null,
    /// isDuplicate: false })` + the seed.
    pub fn begin_add(&mut self) {
        self.dialog_snippet = None;
        self.dialog_is_duplicate = false;
        self.dialog.seed(true, None, false);
    }

    /// One custom row's edit: `snippet: item, isDuplicate: false`.
    pub fn begin_edit(&mut self, item: &SqlSnippetItem) {
        self.dialog_snippet = Some(item.clone());
        self.dialog_is_duplicate = false;
        self.dialog.seed(true, Some(item), false);
    }

    /// One builtin row's duplicate: `snippet: item,
    /// isDuplicate: true`.
    pub fn begin_duplicate(&mut self, item: &SqlSnippetItem) {
        self.dialog_snippet = Some(item.clone());
        self.dialog_is_duplicate = true;
        self.dialog.seed(true, Some(item), true);
    }

    /// The dialog's `onClose`: the triple resets closed.
    pub fn close_dialog(&mut self) {
        self.dialog.seed(false, None, false);
        self.dialog_snippet = None;
        self.dialog_is_duplicate = false;
    }

    /// `existingPrefixes`: every builtin and custom prefix, minus
    /// the edited snippet's own (a duplicate keeps the source's
    /// prefix in the set — hence the `_copy` seed).
    pub fn existing_prefixes(&self) -> Vec<String> {
        let mut all: Vec<String> = builtin_sql_snippets()
            .iter()
            .map(|s| s.prefix.clone())
            .chain(self.custom_snippets().iter().map(|s| s.prefix.clone()))
            .collect();
        if !self.dialog_is_duplicate {
            if let Some(own) = &self.dialog_snippet {
                let own = own.prefix.clone();
                all.retain(|p| *p != own);
            }
        }
        all
    }

    /// `handleSave`'s validation gate alone (the host mints the
    /// fresh id only past it — React's order: `crypto.randomUUID`
    /// runs after the checks).
    pub fn validate_snippet(&mut self) -> Result<(), SnippetSaveError> {
        let edited_id: Option<&str> = if self.dialog_is_duplicate {
            None
        } else {
            self.dialog_snippet.as_ref().map(|s| s.id.as_str())
        };
        let existing = self.existing_prefixes();
        self.dialog.validate(edited_id, &existing)
    }

    /// `handleSaveSnippet` + the dialog's save tail: validate
    /// through the draft (an edit keeps its id; a duplicate takes
    /// the fresh one), replace-by-id-or-append, close, and answer
    /// the updated list for the host's `onUpdateSnippets`. A
    /// validation failure keeps the dialog open with its error
    /// (the host gates its mint through [`Self::validate_snippet`]
    /// first — a refused save never consumes one).
    pub fn save_snippet(
        &mut self,
        fresh_id: String,
    ) -> Result<Vec<SqlSnippetItem>, SnippetSaveError> {
        let edited_id: Option<&str> = if self.dialog_is_duplicate {
            None
        } else {
            self.dialog_snippet.as_ref().map(|s| s.id.as_str())
        };
        let existing = self.existing_prefixes();
        let item = self.dialog.save(edited_id, || fresh_id, &existing)?;
        match self
            .settings
            .sql_snippets
            .iter_mut()
            .find(|s| s.id == item.id)
        {
            Some(slot) => *slot = item,
            None => self.settings.sql_snippets.push(item),
        }
        // React: `onSave(item); onClose();`
        self.close_dialog();
        Ok(self.settings.sql_snippets.clone())
    }

    /// `handleDeleteSnippet`'s confirm half: arm the warning confirm
    /// with the `{prefix}` message and remember the target.
    pub fn request_delete(&mut self, item: &SqlSnippetItem) -> u64 {
        let message = t("query.snippets.deleteConfirmMessage").replace("{prefix}", &item.prefix);
        self.pending_delete = Some(item.id.clone());
        self.confirm.open(ConfirmOptionsVm {
            title: t("query.snippets.deleteConfirmTitle").to_owned(),
            message,
            kind: ConfirmKind::Warning,
            ..ConfirmOptionsVm::default()
        })
    }

    /// The id the pending delete confirm targets (the audit's
    /// observation; the host never reads it).
    pub fn pending_delete_id(&self) -> Option<&str> {
        self.pending_delete.as_deref()
    }

    /// The confirm's resolution: OK filters the target out and
    /// answers the updated list for `onUpdateSnippets`; every other
    /// answer (or a stale request) keeps it.
    pub fn resolve_confirm(&mut self, result: bool) -> Option<Vec<SqlSnippetItem>> {
        let ok = matches!(self.confirm.answer_pending(result), Some(true));
        let target = self.pending_delete.take();
        if !ok {
            return None;
        }
        let Some(id) = target else { return None };
        self.settings.sql_snippets.retain(|s| s.id != id);
        Some(self.settings.sql_snippets.clone())
    }

    /// `showStatus`: stamp the message and hand out the timer id
    /// (the host arms the 3s timeout; a newer status supersedes the
    /// previous timer the way `clearTimeout` does).
    pub fn show_status(&mut self, message: &str) -> u32 {
        self.status_timer_next = self.status_timer_next.saturating_add(1);
        let id = self.status_timer_next;
        self.status_message = Some(message.to_owned());
        self.status_timer = Some(id);
        id
    }

    /// The 3s timeout's firing: only the live timer clears (a
    /// superseded one lands here and is discarded).
    pub fn status_fired(&mut self, timer: u32) -> bool {
        if self.status_timer == Some(timer) {
            self.status_message = None;
            self.status_timer = None;
            true
        } else {
            false
        }
    }

    /// `exportEditorSettings(settings)` — the pure build; the
    /// host supplies the `exportedAt` stamp (React's
    /// `new Date().toISOString()`).
    pub fn export_json(&self, exported_at: &str) -> String {
        export_editor_settings(&self.settings, exported_at)
    }

    /// `handleImport`'s parse half: the pure validation, with the
    /// invalid status already raised on failure (the React `catch`
    /// arm). `Some(imported)` hands the host the settings to apply
    /// (its `updateSettings`); the success status comes after that
    /// write, through [`Self::note_import_ok`] (a rejected write
    /// lands in [`Self::note_import_invalid`], the same `catch`).
    pub fn import_text(&mut self, text: &str) -> Option<ImportedEditorSettings> {
        match import_editor_settings(text) {
            Ok(imported) => Some(imported),
            Err(_) => {
                self.show_status(t("query.importSettingsInvalid"));
                None
            }
        }
    }

    /// `showStatus(t('query.exportSettingsSuccess'))`.
    pub fn note_export_ok(&mut self) -> u32 {
        self.show_status(t("query.exportSettingsSuccess"))
    }

    /// `showStatus(String(e))` — the clipboard write's failure.
    pub fn note_export_error(&mut self, message: &str) -> u32 {
        self.show_status(message)
    }

    /// `showStatus(t('query.importSettingsSuccess'))` — after the
    /// store write accepted the import.
    pub fn note_import_ok(&mut self) -> u32 {
        self.show_status(t("query.importSettingsSuccess"))
    }

    /// `showStatus(t('query.importSettingsInvalid'))` — the parse,
    /// clipboard or store-write failure.
    pub fn note_import_invalid(&mut self) -> u32 {
        self.show_status(t("query.importSettingsInvalid"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    fn snippet(id: &str, prefix: &str) -> SqlSnippetItem {
        SqlSnippetItem {
            id: id.to_owned(),
            prefix: prefix.to_owned(),
            description_key: format!("{prefix} description"),
            template: format!("SELECT {prefix};"),
        }
    }

    fn settings_input() -> EditorSettingsExportInput {
        EditorSettingsExportInput {
            editor_font_size: Some(14.0),
            editor_font_family: Some("Fira Code".to_owned()),
            completion_quote_policy: Some("always".to_owned()),
            completion_include_table_prefix: None,
            keymap_preset: Some("dbeaver".to_owned()),
            custom_keymap: vec![("editor.execute".to_owned(), "ctrl-enter".to_owned())],
            sql_format_options: Some(json!({
                "keywordCase": "upper",
                "linesBetweenQueries": 2,
            })),
            sql_execution_strategy: Some("entire_script".to_owned()),
            sql_snippets: vec![snippet("user-s1", "selc")],
        }
    }

    /// The React `exports only whitelisted safe editor and snippet
    /// properties` + `imports valid exported json correctly` pair.
    #[test]
    fn the_export_whitelists_and_the_import_round_trips() {
        let json = export_editor_settings(&settings_input(), "2026-01-01T00:00:00.000Z");
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["version"], 1);
        assert_eq!(parsed["exportedAt"], "2026-01-01T00:00:00.000Z");
        assert_eq!(parsed["editor"]["fontSize"].as_f64(), Some(14.0));
        assert_eq!(parsed["editor"]["fontFamily"], "Fira Code");
        assert_eq!(parsed["editor"]["keymapPreset"], "dbeaver");
        assert_eq!(
            parsed["editor"]["customKeymap"]["editor.execute"],
            "ctrl-enter"
        );
        assert_eq!(parsed["editor"]["sqlExecutionStrategy"], "entire_script");
        assert_eq!(parsed["sqlSnippets"].as_array().unwrap().len(), 1);
        assert_eq!(parsed["sqlSnippets"][0]["prefix"], "selc");
        // An unset field stays absent (not null).
        assert!(parsed["editor"]
            .get("completionIncludeTablePrefix")
            .is_none());
        // Sensitive settings can never appear: the builder copies
        // only the whitelist keys.
        assert!(parsed.get("theme").is_none());
        assert!(parsed.get("mcpAllowedConnectionIds").is_none());
        assert!(parsed.get("driverSettings").is_none());
        assert!(parsed.get("wappSettings").is_none());

        let imported = import_editor_settings(&json).unwrap();
        assert_eq!(imported.editor_font_size, Some(14.0));
        assert_eq!(imported.editor_font_family.as_deref(), Some("Fira Code"));
        assert_eq!(
            imported.sql_execution_strategy.as_deref(),
            Some("entire_script")
        );
        assert_eq!(imported.sql_snippets.as_ref().unwrap().len(), 1);
        assert_eq!(imported.sql_snippets.as_ref().unwrap()[0].prefix, "selc");
        // An absent preference stays absent ("leaves the current
        // preference unchanged when importing older settings").
        assert_eq!(imported.completion_include_table_prefix, None);
    }

    /// The `round-trips the table prefix preference` cases.
    #[test]
    fn the_table_prefix_preference_round_trips_both_ways() {
        for enabled in [true, false] {
            let input = EditorSettingsExportInput {
                completion_include_table_prefix: Some(enabled),
                ..EditorSettingsExportInput::default()
            };
            let json = export_editor_settings(&input, "now");
            let parsed: Value = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed["editor"]["completionIncludeTablePrefix"], enabled);
            let imported = import_editor_settings(&json).unwrap();
            assert_eq!(imported.completion_include_table_prefix, Some(enabled));
        }
    }

    /// The `ignores invalid table prefix preferences` cases: a
    /// wrong-typed value is skipped, not an error.
    #[test]
    fn invalid_table_prefix_values_are_ignored() {
        for value in [json!("false"), json!(0), json!(null), json!({})] {
            let text = json!({ "editor": { "completionIncludeTablePrefix": value } }).to_string();
            let imported = import_editor_settings(&text).unwrap();
            assert_eq!(
                imported.completion_include_table_prefix, None,
                "the {value} payload is skipped"
            );
        }
    }

    /// The `rejects invalid json` cases.
    #[test]
    fn broken_payloads_refuse_the_read() {
        assert_eq!(
            import_editor_settings("invalid json"),
            Err(ImportEditorSettingsError::InvalidJson)
        );
        assert_eq!(
            import_editor_settings("123"),
            Err(ImportEditorSettingsError::RootNotObject)
        );
    }

    /// The out-of-vocabulary enum strings are skipped; the snippet
    /// filter keeps the rows React's filter keeps (a missing
    /// `descriptionKey` rides as the empty string).
    #[test]
    fn the_vocabulary_and_snippet_filters_follow_react() {
        let text = json!({
            "editor": {
                "keymapPreset": "vim",
                "completionQuotePolicy": "always",
                "sqlExecutionStrategy": "yolo",
                "customKeymap": { "a": "Mod-Enter", "b": 5 },
            },
            "sqlSnippets": [
                { "id": "a", "prefix": "pa", "template": "T" },
                { "id": "b", "prefix": 7, "template": "T" },
                { "id": "c", "prefix": "pc" },
                "junk",
                { "id": "d", "prefix": "pd", "template": "TD", "descriptionKey": "desc" },
            ],
        })
        .to_string();
        let imported = import_editor_settings(&text).unwrap();
        assert_eq!(imported.keymap_preset, None, "vim is not a preset");
        assert_eq!(imported.completion_quote_policy.as_deref(), Some("always"));
        assert_eq!(
            imported.sql_execution_strategy, None,
            "yolo is not a strategy"
        );
        let keymap = imported.custom_keymap.unwrap();
        assert_eq!(keymap["a"], json!("Mod-Enter"), "string values ride");
        assert_eq!(keymap["b"], json!(5), "non-strings ride opaque");
        let snippets = imported.sql_snippets.unwrap();
        assert_eq!(snippets.len(), 2, "only the id+prefix+template rows keep");
        assert_eq!(
            snippets[0].description_key, "",
            "a missing descriptionKey lands empty"
        );
        assert_eq!(snippets[1].description_key, "desc");
    }

    /// `existingPrefixes`: builtin + custom, minus the edited
    /// snippet's own prefix; a duplicate keeps the source's.
    #[test]
    fn the_existing_prefixes_exclude_only_the_edited_own() {
        let mut state = SqlSnippetsCardState::new(&EditorSettingsExportInput {
            sql_snippets: vec![snippet("user-s1", "myown")],
            ..EditorSettingsExportInput::default()
        });
        // Closed: every prefix counts.
        let all = state.existing_prefixes();
        assert!(all.contains(&"sel*".to_owned()), "builtin prefixes count");
        assert!(all.contains(&"myown".to_owned()), "custom prefixes count");
        // Editing `myown`: its own prefix leaves the set.
        state.begin_edit(&snippet("user-s1", "myown"));
        let editing = state.existing_prefixes();
        assert!(
            !editing.contains(&"myown".to_owned()),
            "the own prefix leaves"
        );
        assert!(editing.contains(&"sel*".to_owned()));
        // Duplicating `myown`: the source's prefix stays in the set.
        state.begin_duplicate(&snippet("user-s1", "myown"));
        let duplicating = state.existing_prefixes();
        assert!(
            duplicating.contains(&"myown".to_owned()),
            "the duplicate's source stays"
        );
    }

    /// `handleSaveSnippet`: an edit replaces by id, an add/duplicate
    /// appends under the fresh id; both close the dialog; a
    /// validation failure keeps it open.
    #[test]
    fn the_save_replaces_or_appends_and_closes() {
        let mut state = SqlSnippetsCardState::new(&EditorSettingsExportInput {
            sql_snippets: vec![snippet("user-s1", "old*")],
            ..EditorSettingsExportInput::default()
        });
        // An edit replaces by id.
        state.begin_edit(&snippet("user-s1", "old*"));
        state.dialog.prefix = TextEdit::new("new*".to_owned());
        state.dialog.template = TextEdit::new("SELECT 2;".to_owned());
        let updated = state.save_snippet("fresh".to_owned()).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].id, "user-s1", "the edited id is kept");
        assert_eq!(updated[0].prefix, "new*");
        assert!(!state.dialog.open, "the dialog closes");
        assert!(state.dialog_snippet.is_none());
        // An add appends under the fresh id.
        state.begin_add();
        state.dialog.prefix = TextEdit::new("added*".to_owned());
        state.dialog.template = TextEdit::new("SELECT 3;".to_owned());
        let updated = state.save_snippet("fresh-2".to_owned()).unwrap();
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[1].id, "fresh-2");
        // A duplicate takes the fresh id too.
        state.begin_duplicate(&snippet("user-s1", "new*"));
        state.dialog.prefix = TextEdit::new("newer*".to_owned());
        state.dialog.template = TextEdit::new("SELECT 4;".to_owned());
        let updated = state.save_snippet("fresh-3".to_owned()).unwrap();
        assert_eq!(updated.len(), 3);
        assert_eq!(updated[2].id, "fresh-3");
        // A duplicate prefix is refused: the gate errors first (the
        // host never mints), the dialog stays open.
        state.begin_add();
        state.dialog.prefix = TextEdit::new("NEW*".to_owned());
        state.dialog.template = TextEdit::new("SELECT 5;".to_owned());
        assert_eq!(
            state.validate_snippet(),
            Err(SnippetSaveError::PrefixDuplicate)
        );
        assert!(state.dialog.open, "a refused save keeps the dialog");
    }

    /// `handleDeleteSnippet`: OK removes the row; a decline keeps
    /// it; a stale answer never lands.
    #[test]
    fn the_delete_confirm_removes_only_on_ok() {
        let mut state = SqlSnippetsCardState::new(&EditorSettingsExportInput {
            sql_snippets: vec![snippet("user-s1", "a*"), snippet("user-s2", "b*")],
            ..EditorSettingsExportInput::default()
        });
        let id = state.request_delete(&snippet("user-s1", "a*"));
        assert!(state.confirm.is_open());
        // A decline keeps the list.
        assert_eq!(state.resolve_confirm(false), None);
        assert_eq!(state.custom_snippets().len(), 2);
        assert!(state.pending_delete_id().is_none(), "the target clears");
        // OK removes the row.
        let id = state.request_delete(&snippet("user-s2", "b*"));
        let _ = id;
        let updated = state.resolve_confirm(true).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].id, "user-s1");
        assert_eq!(state.custom_snippets().len(), 1);
        // No request pending: a late answer never lands.
        assert!(!state.confirm.is_open());
        assert_eq!(state.resolve_confirm(true), None);
        assert_eq!(state.custom_snippets().len(), 1, "the list is untouched");
    }

    /// `showStatus`: a newer status supersedes the old timer; only
    /// the live firing clears.
    #[test]
    fn the_status_line_follows_the_timer_ref() {
        let mut state = SqlSnippetsCardState::new(&EditorSettingsExportInput::default());
        let first = state.note_export_ok();
        assert_eq!(
            state.status_message,
            Some(t("query.exportSettingsSuccess").to_owned())
        );
        // A newer status replaces the message and the timer.
        let second = state.note_import_ok();
        assert_eq!(
            state.status_message,
            Some(t("query.importSettingsSuccess").to_owned())
        );
        // The superseded timer's firing is discarded.
        assert!(!state.status_fired(first));
        assert!(state.status_message.is_some());
        // The live timer clears.
        assert!(state.status_fired(second));
        assert_eq!(state.status_message, None);
        assert_eq!(state.status_timer, None);
    }
}
