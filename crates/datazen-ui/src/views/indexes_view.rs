//! Port of `packages/frontend/src/windows/connection/IndexesView.tsx`.
//!
//! The connected structure view owns the index metadata and its table
//! renderer. This module owns the shared loading/error presentation and the
//! create/delete dialog draft. The live host supplies capabilities and exact
//! reviewed plans; the UI never invents SQL or default index metadata.
//!
//! Dialog controls retain their existing observation keys. The connected list
//! exposes the actual per-owner navigation and create/delete actions, with no
//! second generic table or mock loader.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use crate::relation_metadata::ColumnSchema;
use crate::ui::copyable::CopyableError;
use crate::ui::spinner::{Spinner, SpinnerSize};

pub(super) mod dialogs;

pub const LOADING_KEY: &str = "idx-loading";
pub const ERROR_KEY: &str = "idx-error";
pub const CREATE_KEY: &str = "idx-create-dialog";
pub const DELETE_KEY: &str = "idx-delete-dialog";

/// Presentation labels for widely supported index methods. The driver owns the
/// available values; unknown methods are displayed verbatim.
pub fn index_method_label(method: &str) -> &str {
    match method {
        "btree" => "B-Tree",
        "hash" => "Hash",
        "gin" => "GIN",
        "gist" => "GiST",
        _ => method,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexesIdentity {
    pub table_name: String,
    pub safe_mode: bool,
}

/// The native create/delete dialog's local fields, not the structure list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexesViewState {
    pub columns: Vec<ColumnSchema>,
    pub error: String,
    pub show_create: bool,
    pub delete_target: Option<String>,
    pub submitting: bool,
    pub selected_cols: Vec<String>,
    /// React's `indexName` input; seeded by `suggestedIndexName` on open.
    pub index_name: TextEdit,
    pub name_touched: bool,
    pub is_unique: bool,
    pub index_type: String,
    pub method_open: bool,
    pub capabilities: Option<datazen_sql::schema::StructureCapabilities>,
    pub reviewed: Option<datazen_ui_api::NativeReviewedIndexPlan>,
    pub review_error: Option<(datazen_ui_api::NativeIndexChange, String)>,
}

/// In-place dialog edits and explicit typed host commands share one reducer.
/// Catalog loading and retry belong to the connected structure read owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexesAction {
    OpenCreate,
    CloseCreate,
    ToggleColumn(String),
    SetUnique(bool),
    SetMethod(String),
    ToggleMethodOptions,
    CloseMethodOptions,
    RequestDelete(String),
    CancelDelete,
    /// The Native host consumes the currently reviewed typed create draft.
    CreateIndex,
    /// The Native host plans the exact confirmed index removal.
    DropIndex,
}

pub type IndexesActionFn<S> = Rc<dyn Fn(&mut S, IndexesAction) + 'static>;
pub type IndexesNameEditFn<S> = Rc<dyn for<'b> Fn(&'b mut S, &str) -> &'b mut TextEdit + 'static>;
type PressFn<S> = Rc<dyn Fn(&mut S) + 'static>;

/// The actual dialog action channel. Table navigation is owned by the
/// connected structure view, rather than a second list renderer.
pub(super) struct IndexesHostPort<S> {
    pub on_action: Option<IndexesActionFn<S>>,
}

fn emit<S: 'static>(
    on_action: &Option<IndexesActionFn<S>>,
    action: IndexesAction,
) -> Option<PressFn<S>> {
    let callback = on_action.clone();
    Some(Rc::new(move |s: &mut S| {
        if let Some(callback) = &callback {
            callback(s, action.clone());
        }
    }))
}

pub use super::structure_index_table::suggested_index_name;

impl IndexesViewState {
    /// The reference host reducer: local edits are applied here, commands stay
    /// for the host to execute. `table_name` feeds the auto-name behaviour.
    pub fn reduce(&mut self, action: &IndexesAction, table_name: &str) {
        match action {
            IndexesAction::OpenCreate => {
                self.show_create = true;
                self.selected_cols.clear();
                self.index_name = TextEdit::new(suggested_index_name(table_name, &[]));
                self.name_touched = false;
                self.is_unique = false;
                self.index_type = String::new();
                self.method_open = false;
                self.capabilities = None;
                self.reviewed = None;
                self.review_error = None;
            }
            IndexesAction::CloseCreate => self.show_create = false,
            IndexesAction::ToggleColumn(column) => {
                if let Some(at) = self.selected_cols.iter().position(|c| c == column) {
                    self.selected_cols.remove(at);
                } else {
                    self.selected_cols.push(column.clone());
                }
                if !self.name_touched {
                    self.index_name =
                        TextEdit::new(suggested_index_name(table_name, &self.selected_cols));
                }
            }
            IndexesAction::SetUnique(value) => self.is_unique = *value,
            IndexesAction::SetMethod(method) => {
                if self.methods().any(|value| value == method) {
                    self.index_type = method.clone();
                }
                self.method_open = false;
            }
            IndexesAction::ToggleMethodOptions => self.method_open = !self.method_open,
            IndexesAction::CloseMethodOptions => self.method_open = false,
            IndexesAction::RequestDelete(name) => self.delete_target = Some(name.clone()),
            IndexesAction::CancelDelete => self.delete_target = None,
            IndexesAction::CreateIndex | IndexesAction::DropIndex => {
                self.submitting = true;
            }
        }
        self.retire_stale_review(table_name);
    }

    pub fn methods(&self) -> impl Iterator<Item = &str> {
        let allowed = self.capabilities.as_ref().filter(|caps| caps.create_index);
        let fixed = allowed.filter(|caps| !caps.index_type).map(|_| "btree");
        let declared = allowed.filter(|caps| caps.index_type)
            .into_iter().flat_map(|caps| caps.index_methods.iter().map(String::as_str));
        fixed.into_iter().chain(declared)
    }

    pub fn method_label<'a>(&self, method: &'a str) -> &'a str {
        let label = index_method_label(method);
        if label != method && self.methods().any(|other| other != method && other == label) {
            method
        } else {
            label
        }
    }

    /// Keep the actual delivered driver authority and choose only an offered
    /// initial method. Explicit user selections must not silently change.
    pub fn accept_capabilities(&mut self, capabilities: datazen_sql::schema::StructureCapabilities) {
        let initial = self.capabilities.is_none();
        self.capabilities = Some(capabilities);
        if initial {
            let method = self.methods()
                .find(|method| method.eq_ignore_ascii_case("btree"))
                .or_else(|| self.methods().next())
                .unwrap_or_default().to_owned();
            self.index_type = method;
        }
    }

    pub fn edit_name(&mut self, table: &str) -> &mut TextEdit {
        if self.index_name.text != suggested_index_name(table, &self.selected_cols) {
            self.name_touched = true;
        }
        &mut self.index_name
    }

    pub fn valid_method(&self) -> bool {
        self.methods().any(|method| method == self.index_type)
    }

    pub fn ready_draft(&self, table: &str) -> Option<datazen_ui_api::NativeIndexChange> {
        use datazen_ui_api::NativeIndexChange;
        if self.selected_cols.is_empty() || !self.valid_method() {
            return None;
        }
        Some(NativeIndexChange::Create {
            name: self.effective_name(table),
            columns: self.selected_cols.clone(),
            unique: self.is_unique,
            method: self.index_type.clone(),
        })
    }

    pub fn matches_draft(&self, table: &str, draft: &datazen_ui_api::NativeIndexChange) -> bool {
        use datazen_ui_api::NativeIndexChange;
        let NativeIndexChange::Create { name, columns, unique, method } = draft else {
            return false;
        };
        let typed = self.index_name.text.trim();
        let matches_name = if typed.is_empty() {
            name == &suggested_index_name(table, &self.selected_cols)
        } else {
            name == typed
        };
        matches_name && columns == &self.selected_cols && *unique == self.is_unique
            && method == &self.index_type && self.methods().any(|value| value == method)
    }

    pub fn current_review(&self, table: &str) -> Option<&datazen_ui_api::NativeReviewedIndexPlan> {
        self.reviewed.as_ref().filter(|reviewed| self.matches_draft(table, &reviewed.change))
    }

    pub fn current_review_error(&self, table: &str) -> Option<&str> {
        self.review_error.as_ref().filter(|(draft, _)| self.matches_draft(table, draft))
            .map(|(_, error)| error.as_str())
    }

    /// Keep one current review/error only. A draft edit must not bring an
    /// earlier receipt back into view when the user returns to its values.
    pub fn retire_stale_review(&mut self, table: &str) -> bool {
        let stale_plan = self.reviewed.is_some() && self.current_review(table).is_none();
        let stale_error = self.review_error.is_some() && self.current_review_error(table).is_none();
        if stale_plan {
            self.reviewed = None;
        }
        if stale_error {
            self.review_error = None;
        }
        stale_plan || stale_error
    }

    /// React's `indexName.trim() || autoName`.
    pub fn effective_name(&self, table_name: &str) -> String {
        let typed = self.index_name.text.trim();
        if typed.is_empty() {
            suggested_index_name(table_name, &self.selected_cols)
        } else {
            typed.to_owned()
        }
    }
}

fn index_control<S: 'static>(element: El, key: String, press: Option<PressFn<S>>) -> El {
    match press {
        Some(press) => {
            let pointer = press.clone();
            crate::ui::dialog::focused_enter(
                element
                    .focusable(true)
                    .on_press(move |s: &mut S| pointer(s)),
                key,
                move |s: &mut S, _| press(s),
            )
        }
        None => element.disabled(true),
    }
}

pub(super) fn load_status<S: 'static>(
    loading: bool,
    error: Option<&str>,
    retry: Rc<dyn Fn(&mut S)>,
    dark: bool,
) -> Option<El> {
    let k = kit(dark);
    if loading {
        return Some(
            crate::ui::layout::pane(LOADING_KEY)
                .center()
                .gap(8.0)
                .child(
                    Spinner::new("idx-loading-spinner")
                        .size(SpinnerSize::Lg)
                        .build(dark),
                )
                .child(typography::secondary(k, t("indexes.loading")).key("idx-loading-text")),
        );
    }
    if let Some(error) = error {
        let error = if error.is_empty() {
            t("indexes.loadFailed")
        } else {
            error
        };
        let pointer = retry.clone();
        let retry_button =
            crate::ui::button::regular(t("common.retry"), rune_kit::ButtonVariant::Outline)
                .on_press(move |state: &mut S| pointer(state))
                .build_keyed(k, "idx-retry")
                .min_w(70.0)
                .h(28.0);
        let retry = crate::ui::dialog::focused_enter(
            retry_button,
            "idx-retry".to_owned(),
            move |state, _| retry(state),
        );
        return Some(
            crate::ui::layout::pane(ERROR_KEY)
                .center()
                .gap(8.0)
                .padding(16.0)
                .child(
                    CopyableError::new("idx-error-text", error)
                        .text_style(typography::BODY)
                        .build::<S>(k)
                        .max_w(512.0)
                        .items_center(),
                )
                .child(retry),
        );
    }

    None
}
