//! Rune ports of `packages/frontend/src/components/export/**`.
//!
//! | React source | Rune module |
//! |---|
//! | `ExportSuccessPanel.tsx` (T014) | `export_success_panel` |
//! | `ExportColumnPicker.tsx` (T063) | `export_column_picker` |
//!
//! Shared, host-owned export form vocabulary and its UI components.

#[allow(unused_imports)] // the export-dialog wiring is the production consumer
pub use export_column_picker::{
    ExportColumnPicker, ExportColumnPickerColumn, IsSelectedFn, PickerActionFn, ToggleColumnFn,
};
#[allow(unused_imports)] // the export-dialog wiring is the production consumer
pub use export_success_panel::ExportSuccessPanel;

pub mod export_column_picker;
pub mod export_success_panel;


/// The single, grid and batch export views project the same four UI states.
/// The actual request, attachment, selection, error and job remain owned by
/// each caller; this is not a new host transport or a shared mutable store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormStatus {
    #[default]
    Form,
    Exporting,
    Success,
    Aborted,
}
