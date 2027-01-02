//! Port of `packages/frontend/src/windows/connection/IndexesView.tsx`.
//!
//! React loads a table's indexes with `getCachedTableSchema`, shows a spinner
//! while loading, a `CopyableError` on failure, a translated empty state when
//! there are none, and a six-column table otherwise. The two modals (create
//! index / confirm delete) are overlays on top of that table. This port keeps
//! the dialog shape. The live host supplies actual capabilities and the
//! reviewed driver plan; UI requests typed operations without generating SQL.
//!
//! ## Keys
//!
//! React's `data-testid`s are kept verbatim as observation handles:
//! `idx-edit-in-structure`, `idx-edit-in-structure-empty`, `idx-new-index`,
//! `idx-sql-preview` and `idx-delete-index`. The per-row delete key carries an
//! index-name suffix because Rune keys must be unique; the base string is kept
//! on a hidden marker in the first deletable row.
//!
//! The ordinary table is rendered by the connected structure view. The
//! legacy list composition below remains only until its isolated list tests
//! migrate to that live route; both share the actual dialog renderer.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{el, icon as rune_icon, Icon, TextEdit};

use crate::icons::{ICON_PLUS, ICON_TABLE, ICON_TRASH};
use crate::relation_metadata::{ColumnSchema, IndexInfo};
use crate::ui::copyable::CopyableError;
use crate::ui::spinner::{Spinner, SpinnerSize};

pub(super) mod dialogs;

pub const ROOT_KEY: &str = "indexes-view";
pub const LOADING_KEY: &str = "idx-loading";
pub const ERROR_KEY: &str = "idx-error";
pub const EMPTY_KEY: &str = "idx-empty";
pub const HEADER_KEY: &str = "idx-header";
pub const TABLE_KEY: &str = "idx-table";
pub const HEAD_KEY: &str = "idx-head";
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

/// React's `useState` values plus the create dialog's local fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexesViewState {
    pub indexes: Vec<IndexInfo>,
    pub columns: Vec<ColumnSchema>,
    pub loading: bool,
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

/// Every interaction the view asks the host to apply to `S`. Local UI edits
/// (open/toggle/cancel) and real commands (create/drop/load) share one port so
/// a host reducer can mirror React's `useState` in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexesAction {
    Load,
    Retry,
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

crate::state_macros::state_with_defaults! {
    /// The two host-request channels: all actions, and the optional navigation to
    /// the table-structure editor (React's `onEditStructure` prop).
    pub struct IndexesHostPort<S> {
        pub on_action: Option<IndexesActionFn<S>>,
        pub on_edit_structure: Option<Rc<dyn Fn(&mut S, &str) + 'static>>,
    }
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
    /// React's `loadSchema` prologue: start the spinner, clear the old error.
    pub fn begin_load(&mut self) {
        self.loading = true;
        self.error.clear();
    }

    /// React's `.then` / `.catch`: the schema fills both lists; any empty error
    /// falls back to the translated load-failure sentence. Both clear loading
    /// and submitting because the host reloads after a successful command.
    pub fn apply_load(&mut self, result: Result<(Vec<IndexInfo>, Vec<ColumnSchema>), String>) {
        self.loading = false;
        self.submitting = false;
        match result {
            Ok((indexes, columns)) => {
                self.indexes = indexes;
                self.columns = columns;
                self.error.clear();
            }
            Err(message) => {
                self.indexes.clear();
                self.columns.clear();
                self.error = if message.is_empty() {
                    t("indexes.loadFailed").to_owned()
                } else {
                    message
                };
            }
        }
    }

    /// The reference host reducer: local edits are applied here, commands stay
    /// for the host to execute. `table_name` feeds the auto-name behaviour.
    pub fn reduce(&mut self, action: &IndexesAction, table_name: &str) {
        match action {
            IndexesAction::Load | IndexesAction::Retry => self.begin_load(),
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

/// A small toolbar/modal button with an optional registry icon.
fn button<S: 'static>(
    key: &str,
    label: String,
    icon: Option<&'static Icon>,
    press: Option<PressFn<S>>,
    danger: bool,
    dark: bool,
) -> El {
    let k = kit(dark);
    let fg = if danger { k.c.danger.fg } else { k.c.text_base };
    let mut element = row()
        .key(key.to_owned())
        .role("button")
        .label(label.clone())
        .h(28.0)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .framed(k, crate::ui::BUTTON_RADIUS, k.c.surface_raised)
        .child(styled_text(label, k.ty.text_small, fg).key(format!("{key}-label")));
    element.push_some(icon, |icon| rune_icon(icon, 14.0).color(fg));
    index_control(element, key.to_owned(), press)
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

/// Render the view into `layer`. Dialogs are appended as absolute layers so
/// they overlay the table without consuming layout space.
pub fn build<S: 'static>(
    identity: &IndexesIdentity,
    state: &IndexesViewState,
    host: &IndexesHostPort<S>,
    vm_edit: Option<IndexesNameEditFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let retry = emit(&host.on_action, IndexesAction::Retry).unwrap_or_else(|| Rc::new(|_| {}));
    if let Some(status) = load_status(
        state.loading,
        (!state.error.is_empty()).then_some(state.error.as_str()),
        retry,
        dark,
    ) {
        layer.push(status);
        return;
    }
    let k = kit(dark);

    let count = t("common.indexCount").replace("{count}", &state.indexes.len().to_string());
    let mut header = crate::ui::layout::aligned_row(HEADER_KEY, 8.0)
        .px(16.0)
        .py(12.0)
        .child(
            k.base_text(&identity.table_name, k.ty.ui_medium)
                .key("idx-title"),
        )
        .child(typography::secondary(k, count).key("idx-count"))
        .child(row().grow(1.0).h(1.0));

    if let Some(on_edit) = &host.on_edit_structure {
        let table = identity.table_name.clone();
        let on_edit = on_edit.clone();
        header = header.child(button::<S>(
            "idx-edit-in-structure",
            t("indexes.editInStructure").to_owned(),
            Some(&ICON_TABLE),
            Some(Rc::new(move |s: &mut S| on_edit(s, &table))),
            false,
            dark,
        ));
    }
    header = header.child(button::<S>(
        "idx-new-index",
        t("common.newIndex").to_owned(),
        Some(&ICON_PLUS),
        emit(&host.on_action, IndexesAction::OpenCreate),
        false,
        dark,
    ));

    let body = if state.indexes.is_empty() {
        empty_state(identity, host, dark)
    } else {
        table(identity, state, host, dark)
    };
    layer.push(
        crate::ui::layout::pane(ROOT_KEY)
            .min_w(0.0)
            .fill(k.c.surface_base)
            .child(header)
            .child(body),
    );

    if state.show_create {
        dialogs::build_create(identity, state, host, vm_edit, dark, layer);
    }
    if let Some(name) = state.delete_target.as_deref() {
        dialogs::build_delete(identity, state, host, name, dark, layer);
    }
}

fn empty_state<S: 'static>(
    identity: &IndexesIdentity,
    host: &IndexesHostPort<S>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut empty = crate::ui::layout::pane(EMPTY_KEY)
        .center()
        .gap(12.0)
        .child(typography::secondary(k, t("indexes.noIndexes")).key("idx-empty-text"));
    if let Some(on_edit) = &host.on_edit_structure {
        let table = identity.table_name.clone();
        let on_edit = on_edit.clone();
        empty = empty.child(button::<S>(
            "idx-edit-in-structure-empty",
            t("indexes.editInStructure").to_owned(),
            Some(&ICON_TABLE),
            Some(Rc::new(move |s: &mut S| on_edit(s, &table))),
            false,
            dark,
        ));
    }
    empty.child(button::<S>(
        "idx-create-first",
        t("indexes.createFirst").to_owned(),
        Some(&ICON_PLUS),
        emit(&host.on_action, IndexesAction::OpenCreate),
        false,
        dark,
    ))
}

fn table<S: 'static>(
    identity: &IndexesIdentity,
    state: &IndexesViewState,
    host: &IndexesHostPort<S>,
    dark: bool,
) -> El {
    let mut body = crate::ui::layout::pane(TABLE_KEY)
        .min_w(0.0)
        .clip_soft(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(head_row(dark));
    for index in &state.indexes {
        body = body.child(index_row(index, identity, host, dark));
    }
    body
}

/// The six React header titles; widths mirror the equal `w-full` share with a
/// narrower action column.
fn head_row(dark: bool) -> El {
    let k = kit(dark);
    let titles = [
        t("indexes.colName"),
        t("indexes.colColumns"),
        t("indexes.colType"),
        t("indexes.colUnique"),
        t("indexes.colPrimary"),
        t("indexes.colActions"),
    ];
    let mut head = crate::ui::layout::flexible_row(HEAD_KEY)
        .h(32.0)
        .center_y()
        .fill(k.c.layer_02);
    for (at, title) in titles.iter().enumerate() {
        let mut cell = typography::secondary(k, (*title).to_owned())
            .key(format!("idx-head-{at}"))
            .truncate();
        cell = if at == 5 {
            cell.w(64.0)
        } else {
            cell.flex_width()
        };
        head = head.child(cell);
    }
    head
}

fn flag_cell(yes: bool, accent: bool, key: &str, dark: bool) -> El {
    let k = kit(dark);
    let color = if yes {
        if accent {
            k.c.text_accent
        } else {
            k.c.success.fg
        }
    } else {
        k.c.text_muted
    };
    styled_text(if yes { "YES" } else { "NO" }, k.ty.text_small, color)
        .key(key.to_owned())
        .flex_width()
}

fn index_row<S: 'static>(
    index: &IndexInfo,
    identity: &IndexesIdentity,
    host: &IndexesHostPort<S>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut chips = row()
        .key(format!("idx-columns-{}", index.name))
        .flex_width()
        .gap(4.0)
        .center_y();
    for (at, column) in index.columns.iter().enumerate() {
        chips = chips.child(
            row()
                .key(format!("idx-column-{}-{at}", index.name))
                .h(18.0)
                .px(6.0)
                .center_y()
                .radius(4.0)
                .fill(k.alpha(k.c.text_accent, 0.10))
                .child(typography::accent_caption(k, column.clone())),
        );
    }

    let mut actions = row()
        .key(format!("idx-actions-{}", index.name))
        .w(64.0)
        .h(40.0)
        .center_y();
    if !index.is_primary && !identity.safe_mode {
        let mut delete = row()
            .key(format!("idx-delete-index-{}", index.name))
            .size(20.0, 20.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .child(rune_icon(&ICON_TRASH, 14.0).color(k.c.text_muted));
        if let Some(on_action) = &host.on_action {
            let name = index.name.clone();
            let on_action = on_action.clone();
            delete = delete.on_press(move |s: &mut S| {
                on_action(s, IndexesAction::RequestDelete(name.clone()))
            });
        }
        actions = actions.child(delete).child(
            // Keep React's exact `data-testid` string observable once.
            el().key("idx-delete-index").size(0.0, 0.0).a11y_hidden(),
        );
    }

    crate::ui::layout::flexible_row(format!("idx-row-{}", index.name))
        .h(40.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.surface_base)
        .hover(k.c.surface_hover)
        .child(
            typography::code(k, &index.name)
                .key(format!("idx-name-{}", index.name))
                .flex_width()
                .truncate(),
        )
        .child(chips)
        .child(
            row()
                .key(format!("idx-type-{}", index.name))
                .h(20.0)
                .px(6.0)
                .center_y()
                .radius(4.0)
                .fill(k.c.surface_raised)
                .flex_width()
                .child(
                    typography::muted_code(
                        k,
                        index
                            .index_type
                            .clone()
                            .unwrap_or_else(|| "btree".to_owned()),
                    )
                    .key(format!("idx-type-text-{}", index.name)),
                ),
        )
        .child(flag_cell(
            index.is_unique,
            false,
            &format!("idx-unique-{}", index.name),
            dark,
        ))
        .child(flag_cell(
            index.is_primary,
            true,
            &format!("idx-primary-{}", index.name),
            dark,
        ))
        .child(actions)
}
