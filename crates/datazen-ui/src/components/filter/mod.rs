//! Shared filter rules, chips, named views and SQL preview.

mod filter_between_input;
mod filter_condition_chip;
mod filter_connector_toggle;
mod filter_labels;
mod filter_operators;
pub mod filter_sql_preview_dialog;
mod filter_types;
mod filter_values;
pub(crate) mod named_view_menu;

pub use named_view_menu::{
    normalize_view_name, on_error, on_import, on_list, on_remove, on_save, read_view_filters,
    resolve_import_name, scope_key, sort_named_views, step, view_from_state, view_names_equal,
    FilterLogic, MenuState, NamedView, NamedViewAction, NamedViewEffect, NamedViewMenu,
    NamedViewScope, NamedViewVm, ViewFilter, ViewSort, ViewState,
};

pub use filter_between_input::{is_inverted, FilterBetweenInput};
pub use filter_condition_chip::{condition_summary, FilterConditionChip};
pub use filter_connector_toggle::{FilterConnectorLabel, FilterConnectorToggle};
pub use filter_labels::op_label;
pub(crate) use filter_operators::complete_for_table;
pub use filter_operators::is_complete_filter;
pub use filter_operators::{
    cell_types_for_operator, convert_filter_value, filter_operator_meta,
    normalize_operator_for_column, operators_for_column, value_input_for, FilterOperatorGroup,
    FilterOperatorMeta, FilterValueInputKind,
};
pub use filter_types::{FilterColumn, FilterCondition, FilterConnector, FilterValue};
pub use filter_values::{to_pair, to_tokens};
