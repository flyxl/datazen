//! The `windows/schema-diff` subtree ports (the deploy panel is its first;
//! the wizard window's step panels land with their own tasks).

pub mod schema_diff_deploy_panel;
// T323: the limitations dialog's key list (schemaDiffLimitationKeys.ts).
pub mod schema_diff_limitation_keys;
// T149: the wizard's object-selection step (SchemaDiffObjectsStep.tsx).
pub mod schema_diff_objects_step;
// T178: the reviewed plan's content panel (SchemaDiffPlanPanel.tsx; the
// requirements / type-suggestions / rollback-status sections are submodules).
pub mod schema_diff_plan_panel;
// T269: the wizard's table list rail (SchemaDiffTableListPanel.tsx).
pub mod schema_diff_table_list_panel;
// T204: the right review panel (SchemaDiffRightPanel.tsx: tabs + plan /
// deploy bodies + the generate-plan empty state).
pub mod schema_diff_right_panel;
// T229: the two saved-setup dialogs (import config + profile naming).
pub mod schema_diff_saved_setup_dialogs;
// T290: the unified non-table object picker (two side lists grouped by
// kind, the cross-dialect lock, the retry/clear escapes).
pub mod schema_diff_unified_objects_picker;
// T075: the wizard's per-step execution surfaces
// (SchemaDiffExecutionPanels.tsx: compare row, plan step, deploy step).
pub mod schema_diff_execution_panels;
// T372: the clipboard-feedback hook (useSchemaDiffClipboardFeedback.ts;
// the schemaDiffTableNames.ts full port rides in its own module).
pub mod schema_diff_table_names;
pub mod use_schema_diff_clipboard_feedback;
