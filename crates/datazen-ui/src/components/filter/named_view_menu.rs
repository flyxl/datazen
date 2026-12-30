//! Port of `packages/frontend/src/components/filter/NamedViewMenu.tsx`.
//!
//! The saved-views menu is a six-state machine — `idle`, `loading`, `list`,
//! `naming`, `importing`, `error` — with an exit from every state. React keeps
//! the machine in component state and awaits three injected commands plus two
//! file commands. Rune is immediate mode, so:
//!
//! * the whole machine lives in [`NamedViewVm`], which the host embeds in `S`;
//! * [`step`] is the pure transition function: a user [`NamedViewAction`]
//!   mutates the VM and returns the [`NamedViewEffect`]s the host must perform;
//! * the host feeds command answers back with [`on_list`], [`on_save`],
//!   [`on_remove`] and [`on_error`]. No fake async or thread is created.
//!
//! Scope identity, sorting, import names and filter parsing share the
//! datazen-ui-api contract. The menu retains unrecognized operator IDs
//! until the user can see an actionable error.
//!
//! ## Keys
//!
//! React `data-testid`s are kept as the prefix of Rune keys. Where React repeats
//! a testid on every row (`named-view-item`, `named-view-apply`, …) the Rune key
//! carries an id/index suffix to stay unique among siblings, and the bare
//! testid is present once as an inert marker.
//!
//! `ui::menu::Menu` is not used for the panel: React's panel is a state-machine
//! surface (label/inputs/buttons), not a menu listbox. Kit `Button`/`TextField`
//! and the registry icons render it; removal stage: if a menu-style popup is
//! ever required, wrap this panel with `ui::menu::Menu`.

use rune::TextEdit;

use crate::i18n::t;

/// React `MenuState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuState {
    Idle,
    Loading,
    List,
    Naming,
    Importing,
    Error,
}

// matches React's `data-state`; delete with the host view.
impl MenuState {
    pub fn as_str(self) -> &'static str {
        match self {
            MenuState::Idle => "idle",
            MenuState::Loading => "loading",
            MenuState::List => "list",
            MenuState::Naming => "naming",
            MenuState::Importing => "importing",
            MenuState::Error => "error",
        }
    }

    pub fn is_open(self) -> bool {
        self != MenuState::Idle
    }
}

/// React `NamedViewScope`.
pub use datazen_ui_api::{
    NamedViewScope, PortFilterCondition as ViewFilter, SortCondition as ViewSort,
};

pub use datazen_ui_api::FilterConnector as FilterLogic;

/// Menu records retain textual operator IDs until validation.
pub type NamedView = datazen_ui_api::NamedView<ViewFilter, FilterLogic>;

/// The applied (and optionally draft) table state a view is taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewState {
    pub filters: Vec<ViewFilter>,
    pub filter_logic: FilterLogic,
    pub sorts: Vec<ViewSort>,
    pub visible_columns: Option<Vec<String>>,
}

/// The complete observable state of the menu.
#[derive(Clone, Debug)]
pub struct NamedViewVm {
    pub state: MenuState,
    pub scope: NamedViewScope,
    pub views: Vec<NamedView>,
    pub error: String,
    pub notice: String,
    pub name: TextEdit,
    pub renaming_id: Option<String>,
    pub rename_value: TextEdit,
    pub columns: Vec<String>,
    pub dirty: bool,
    pub applied: ViewState,
    pub draft: Option<ViewState>,
}

pub use datazen_ui_api::{
    named_view_scope_key as scope_key, normalize_view_name, normalized_name_key, read_view_filters,
    view_names_equal, ViewFilterReadout as FilterReadout,
};

pub fn sort_named_views(views: &[NamedView]) -> Vec<NamedView> {
    let mut sorted = views.to_vec();
    sorted.sort_by(NamedView::compare);
    sorted
}

pub fn resolve_import_name(name: &str, taken: &[String]) -> String {
    datazen_ui_api::ImportNames::new(taken.iter().map(String::as_str)).reserve(name)
}

/// A view of this state — a new view carries an empty id for the host to mint.
pub fn view_from_state(scope: &NamedViewScope, state: &ViewState, name: &str) -> NamedView {
    NamedView {
        id: String::new(),
        name: name.to_owned(),
        scope: scope.clone(),
        filters: state.filters.clone(),
        filter_logic: state.filter_logic,
        sorts: state.sorts.clone(),
        visible_columns: state.visible_columns.clone(),
        is_default: false,
        raw_where: None,
        column_order: None,
        created_at: String::new(),
        updated_at: None,
    }
}

fn replace_in_list(views: &mut Vec<NamedView>, saved: &NamedView) {
    // React `handleSetDefault`: a default is exclusive within its scope.
    // Clearing here covers every save path (new, rename, default, import).
    if saved.is_default {
        for entry in views.iter_mut() {
            if entry.scope == saved.scope && entry.id != saved.id {
                entry.is_default = false;
            }
        }
    }
    views.retain(|entry| entry.id != saved.id);
    views.push(saved.clone());
    views.sort_by(NamedView::compare);
}

// ---- The state machine -------------------------------------------------------------------------

/// What the menu asks its host to do. No command is performed by the widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamedViewEffect {
    List(NamedViewScope),
    Save(NamedView),
    Remove(String),
    Apply(NamedView),
    ApplyDraft,
    ConfirmDelete(String),
    ConfirmOverwrite { view: NamedView, new_name: String },
    WriteExport { file_name: String },
    ReadImport,
}

/// A user intent. The view binds these to kit presses and field keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamedViewAction {
    Trigger,
    Retry,
    SaveAs,
    CancelNaming,
    Save,
    ApplyFirstAndSave,
    StartRename(String),
    CommitRename(String),
    CancelRename,
    Apply(String),
    SetDefault(String),
    Delete(String),
    Confirm(String),
    CancelConfirm,
    Export,
    Import,
}

fn find_view<'a>(views: &'a [NamedView], id: &str) -> Option<&'a NamedView> {
    views.iter().find(|view| view.id == id)
}

fn scoped(vm: &NamedViewVm) -> Vec<&NamedView> {
    let mut views: Vec<_> = vm
        .views
        .iter()
        .filter(|view| view.scope == vm.scope)
        .collect();
    views.sort_by(|a, b| a.compare(b));
    views
}

fn is_name_taken(vm: &NamedViewVm, name: &str) -> bool {
    scoped(vm)
        .iter()
        .any(|view| view_names_equal(&view.name, name))
}

/// Apply one action. Returns the effects the host must perform; the VM already
/// holds every synchronous transition so the next frame paints the new state.
pub fn step(vm: &mut NamedViewVm, action: NamedViewAction) -> Vec<NamedViewEffect> {
    match action {
        NamedViewAction::Trigger => {
            if vm.state.is_open() {
                close(vm);
                Vec::new()
            } else {
                vm.state = MenuState::Loading;
                vm.error.clear();
                vec![NamedViewEffect::List(vm.scope.clone())]
            }
        }
        NamedViewAction::Retry => {
            vm.state = MenuState::Loading;
            vm.error.clear();
            vec![NamedViewEffect::List(vm.scope.clone())]
        }
        NamedViewAction::SaveAs => {
            vm.name.replace_text(String::new());
            vm.state = MenuState::Naming;
            Vec::new()
        }
        NamedViewAction::CancelNaming => {
            vm.name.replace_text(String::new());
            vm.state = MenuState::List;
            Vec::new()
        }
        NamedViewAction::Save => {
            let name = normalize_view_name(&vm.name.text);
            if name.is_empty() || is_name_taken(vm, &name) {
                return Vec::new();
            }
            let record = view_from_state(&vm.scope, &vm.applied, &name);
            vec![NamedViewEffect::Save(record)]
        }
        NamedViewAction::ApplyFirstAndSave => {
            let name = normalize_view_name(&vm.name.text);
            if name.is_empty() || is_name_taken(vm, &name) {
                return Vec::new();
            }
            let state = vm.draft.clone().unwrap_or_else(|| vm.applied.clone());
            let record = view_from_state(&vm.scope, &state, &name);
            let mut effects = vec![NamedViewEffect::ApplyDraft];
            effects.push(NamedViewEffect::Save(record));
            effects
        }
        NamedViewAction::StartRename(id) => {
            if let Some(view) = find_view(&vm.views, &id) {
                vm.renaming_id = Some(id);
                vm.rename_value.replace_text(view.name.clone());
            }
            Vec::new()
        }
        NamedViewAction::CancelRename => {
            vm.renaming_id = None;
            Vec::new()
        }
        NamedViewAction::CommitRename(id) => {
            let name = normalize_view_name(&vm.rename_value.text);
            vm.renaming_id = None;
            let Some(view) = find_view(&vm.views, &id).cloned() else {
                return Vec::new();
            };
            if name.is_empty() || view_names_equal(&view.name, &name) {
                return Vec::new();
            }
            if scoped(vm)
                .into_iter()
                .any(|entry| entry.id != id && view_names_equal(&entry.name, &name))
            {
                return vec![NamedViewEffect::ConfirmOverwrite {
                    view,
                    new_name: name,
                }];
            }
            vec![NamedViewEffect::Save(NamedView { name, ..view })]
        }
        NamedViewAction::Apply(id) => {
            let Some(view) = find_view(&vm.views, &id).cloned() else {
                return Vec::new();
            };
            let readout = read_view_filters(&view.filters);
            if !readout.unknown_operators.is_empty() {
                vm.error = t("filter.errorUnsupportedOperator")
                    .replace("{operator}", &readout.unknown_operators[0])
                    .replace("{alternatives}", &readout.unknown_operators[1..].join(", "));
                vm.state = MenuState::Error;
                return Vec::new();
            }
            let missing: Vec<&String> = view
                .filters
                .iter()
                .map(|condition| &condition.column)
                .filter(|column| !vm.columns.contains(column))
                .collect();
            if let Some(column) = missing.first() {
                vm.error = t("filter.view.missingColumn").replace("{column}", column);
                vm.state = MenuState::Error;
                return Vec::new();
            }
            // React `handleApply` closes the menu after a successful apply.
            close(vm);
            vec![NamedViewEffect::Apply(view)]
        }
        NamedViewAction::SetDefault(id) => {
            let Some(view) = find_view(&vm.views, &id).cloned() else {
                return Vec::new();
            };
            vec![NamedViewEffect::Save(NamedView {
                is_default: true,
                ..view
            })]
        }
        NamedViewAction::Delete(id) => vec![NamedViewEffect::ConfirmDelete(id)],
        NamedViewAction::Confirm(id) => {
            // The host tells the menu which confirmation was for; a pending
            // rename is encoded in the id as `@rename:<view-id>`.
            if let Some(view_id) = id.strip_prefix("@rename:") {
                let name = normalize_view_name(&vm.rename_value.text);
                let Some(view) = find_view(&vm.views, view_id).cloned() else {
                    return Vec::new();
                };
                // React `handleRename` on a name conflict saves the renamed
                // view under the conflicting view's id (taking it over) and
                // removes the original id. Recompute the conflict from the
                // live state so the takeover id is not lost between the
                // ConfirmOverwrite effect and this confirmation.
                let conflict = scoped(vm)
                    .into_iter()
                    .find(|entry| entry.id != view.id && view_names_equal(&entry.name, &name));
                let takeover_id = conflict
                    .map(|entry| entry.id.clone())
                    .unwrap_or_else(|| view.id.clone());
                return vec![
                    NamedViewEffect::Save(NamedView {
                        id: takeover_id,
                        name,
                        ..view.clone()
                    }),
                    NamedViewEffect::Remove(view.id),
                ];
            }
            vec![NamedViewEffect::Remove(id)]
        }
        NamedViewAction::CancelConfirm => Vec::new(),
        NamedViewAction::Export => {
            vec![NamedViewEffect::WriteExport {
                file_name: format!("{}-views.json", vm.scope.table),
            }]
        }
        NamedViewAction::Import => {
            vm.state = MenuState::Importing;
            vm.error.clear();
            vec![NamedViewEffect::ReadImport]
        }
    }
}

pub(crate) fn close(vm: &mut NamedViewVm) {
    vm.state = MenuState::Idle;
    vm.error.clear();
    vm.notice.clear();
    vm.renaming_id = None;
}

/// The list command answered.
// host result hook; delete with the host view.
pub fn on_list(vm: &mut NamedViewVm, views: Vec<NamedView>) {
    vm.views = views;
    vm.views.sort_by(NamedView::compare);
    vm.state = MenuState::List;
}

/// A save command answered.
// host result hook; delete with the host view.
pub fn on_save(vm: &mut NamedViewVm, saved: NamedView) {
    replace_in_list(&mut vm.views, &saved);
    vm.state = MenuState::List;
    vm.error.clear();
}

/// A remove command answered.
// host result hook; delete with the host view.
pub fn on_remove(vm: &mut NamedViewVm, remaining: Vec<NamedView>) {
    vm.views = remaining;
    vm.views.sort_by(NamedView::compare);
    vm.state = MenuState::List;
}

/// A command failed.
// host result hook; delete with the host view.
pub fn on_error(vm: &mut NamedViewVm, message: String) {
    let classified = if message.contains("grid.view.nameExists") {
        t("filter.view.errorNameExists").to_owned()
    } else {
        message
    };
    vm.error = classified;
    vm.state = MenuState::Error;
}

/// An import file was read: dedupe names and report what the host must save.
// host result hook; delete with the host view.
pub fn on_import(vm: &mut NamedViewVm, incoming: Vec<NamedView>) -> Vec<NamedViewEffect> {
    let mut taken =
        datazen_ui_api::ImportNames::new(scoped(vm).into_iter().map(|view| view.name.as_str()));
    let mut effects = Vec::new();
    let mut imported = 0usize;
    for entry in incoming {
        let readout = read_view_filters(&entry.filters);
        if !readout.unknown_operators.is_empty() {
            let message = t("filter.view.importFailed").replace(
                "{error}",
                &t("filter.errorUnsupportedOperator")
                    .replace("{operator}", &readout.unknown_operators[0])
                    .replace("{alternatives}", &readout.unknown_operators[1..].join(", ")),
            );
            vm.error = message;
            vm.state = MenuState::Error;
            return effects;
        }
        let name = taken.reserve(&entry.name);
        let record = NamedView {
            name,
            scope: vm.scope.clone(),
            ..entry
        };
        effects.push(NamedViewEffect::Save(record));
        imported += 1;
    }
    vm.notice = t("filter.view.importDone").replace("{count}", &imported.to_string());
    vm.state = MenuState::List;
    effects
}

mod view;

pub use view::NamedViewMenu;
