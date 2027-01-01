//! Shared Schema Diff components mounted by the native migration wizard.
// T323: the limitations dialog's key list (schemaDiffLimitationKeys.ts).
pub mod schema_diff_limitation_keys;
// T149: the wizard's object-selection step (SchemaDiffObjectsStep.tsx).
pub mod schema_diff_objects_step;
// T178: the reviewed plan's content panel (SchemaDiffPlanPanel.tsx; the
// requirements / type-suggestions / rollback-status sections are submodules).
pub mod schema_diff_plan_panel;
// T269: the wizard's table list rail (SchemaDiffTableListPanel.tsx).
pub mod schema_diff_table_list_panel;
// T229: the two saved-setup dialogs (import config + profile naming).
pub mod schema_diff_saved_setup_dialogs;
// T290: the unified non-table object picker (two side lists grouped by
// kind, the cross-dialect lock, the retry/clear escapes).
pub mod schema_diff_unified_objects_picker;
// T372: the clipboard-feedback hook (useSchemaDiffClipboardFeedback.ts;
// the schemaDiffTableNames.ts full port rides in its own module).
pub mod schema_diff_table_names;
pub mod use_schema_diff_clipboard_feedback;
