//! Rune ports of `packages/frontend/src/components/admin/**`.
//!
//! | React source | Rune module |
//! |---|---|
//! | `AdminCreateDialog.tsx` (T013) | `admin_create_dialog` (state) + `admin_create_dialog_view` (view) |
//! | `PrivilegeSelector.tsx` (T064) | `privilege_selector` |
//!
//! The create dialogs render optional schema fields directly.

#[allow(unused_imports)]
// the CreateDatabaseDialog / CreateSchemaDialog wiring is the production consumer
pub use admin_create_dialog::{
    AdminCreateDialogConfig, AdminCreateDialogState, AdminCreateExecuteRequest, AdminSchemaField,
};
#[allow(unused_imports)]
// the CreateDatabaseDialog / CreateSchemaDialog wiring is the production consumer
pub use admin_create_dialog_view::AdminCreateDialog;
#[allow(unused_imports)]
// the CreateUserDialog / PrivilegeView wiring is the production consumer
pub use privilege_selector::{
    all_privileges, privilege_groups, visible_privilege_groups, IsPrivilegeSelectedFn,
    PrivilegeGroup, PrivilegeSelector, TogglePrivilegeFn,
};

pub mod admin_create_dialog;
pub mod admin_create_dialog_view;
pub mod privilege_selector;
