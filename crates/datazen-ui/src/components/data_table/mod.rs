//! Rune ports of `packages/frontend/src/components/DataTable/**`.
//!
//! | React source                         | Rune module                 |
//! |--------------------------------------|-----------------------------|
//! | `ColumnPresentationDialog.tsx`     | `column_presentation_dialog` (T054-S1: draft model + pure fns) |
//! |                                      | + `column_presentation_validation` (T054-S1: JSON validators) |
//! |                                      | + `column_presentation_plan` (T054-S2: plan / preview) |
//! |                                      | + `column_presentation_rules` (T054-S2: registry + rules) |
//! |                                      | + `column_presentation_dialog_state` (T054-S2: state + save/enable) |
//! |                                      | + `column_presentation_dialog_view` (T054-S2: render) |
//! | `ColumnStatsDialog.tsx`              | `column_stats_dialog`       |
//! | `DataExportDialog.tsx`                | `data_export_dialog` (T132: VM + view) + `data_export_dialog_options` (T132: the `lib/exportDialogShared.ts` vocabulary) |
//! | `DetailPanel.tsx` (T236)             | `detail_panel` (the row-detail drawer: search, field rows, presentation wiring, BUG-005 editor) |
//! | `QuickLookDialog.tsx` (T236 → T378) | `quick_look_dialog` (T236 starts the file with the `isBlobType` / `isJsonValue` / `prettyJson` helpers the drawer imports; T378 adds the dialog) |
//! | Column descriptors shared with the detail panel | `table_header` |
//! | `editors/activeEditor.ts` (T405)     | `editors::active_editor`    |
pub mod column_presentation_dialog;
pub mod column_presentation_dialog_state;
pub mod column_presentation_dialog_view;
pub mod column_presentation_plan;
pub mod column_presentation_rules;
pub mod column_presentation_validation;
pub mod column_stats_dialog;
pub mod data_export_dialog;
pub mod data_export_dialog_options;
pub mod detail_panel;
pub mod editors;
pub mod quick_look_dialog;
pub mod set_value_date_dialog;
pub mod table_column_filter;
pub mod table_filter_toolbar;
pub mod table_header;
