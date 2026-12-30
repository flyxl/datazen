//! Connection fields for the file form variant, ported 1:1 from
//! `packages/frontend/src/components/connection/FileConnectionFields.tsx`.
//!
//! React owns eleven `useState` values and three async `adb` commands. Rune has
//! no hooks and no IPC in a component, so the values live in an explicit
//! [`FileFieldsState`] owned by the host, presses become [`FileFieldsAction`]s,
//! and answers come back as [`FileFieldsEvent`]s through
//! [`FileFieldsState::apply`]. [`FileFieldsPort`] is the injected host port for
//! the native path picker and the three ADB calls — no fake IPC, no threads.
//!
//! ## Local mirrors (removal stages)
//!
//! `AdbPackage` / `AdbDatabaseFile` come from React `commands/adb.ts`; the
//! kernel has no Rust DTO for them. Remove when that command layer is ported.
//! `FileFieldsPort` is only needed until the connection form host wires it.
//!
//! ## Keys
//!
//! The file path keeps T103's `new-conn-db-file-path` (and `-error`) keys so
//! replacing its stand-in is invisible to existing tests. `PathInput` adds
//! `-input` / `-browse`. ADB controls use the same `new-conn-adb-*` prefix.
//! All strings come from the locale pack; no key is invented.

use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{row, El, TextEdit};

use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::label::Label;
use crate::ui::path_input::PathInput;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

/// `AdbPackage` from React `commands/adb.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbPackage {
    pub package_name: String,
}

/// `AdbDatabaseFile` from React `commands/adb.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdbDatabaseFile {
    pub path: String,
    pub name: String,
}

/// Which select listbox is open (Rune's select needs its open state from us).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSelect {
    Package,
    Database,
}

/// All `useState` values of the React component, owned by the host.
#[derive(Clone, Debug, Default)]
pub struct FileFieldsState {
    pub adb_mode: bool,
    pub packages: Vec<AdbPackage>,
    pub databases: Vec<AdbDatabaseFile>,
    pub selected_package: String,
    pub selected_db_path: String,
    pub package_filter: TextEdit,
    pub loading_packages: bool,
    pub loading_databases: bool,
    pub pulling: bool,
    pub error: String,
    pub success: String,
    pub open_select: Option<FileSelect>,
}

/// Presses the component asks its owner to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileFieldsAction {
    PickPath,
    ToggleAdb,
    ToggleSelect(Option<FileSelect>),
    SelectPackage(String),
    SelectDatabase(String),
    Pull,
}

/// Async answers the host feeds back into [`FileFieldsState::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileFieldsEvent {
    PackagesLoaded(Result<Vec<AdbPackage>, String>),
    DatabasesLoaded(Result<Vec<AdbDatabaseFile>, String>),
    DatabasePulled(Result<Option<String>, String>),
    PathPicked(Option<String>),
}

/// What the surrounding form must do with an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileFieldsOutput {
    SetDatabase(String),
}

/// Injected host port: native path picker plus the three ADB commands.
pub trait FileFieldsPort {
    fn pick_path(&mut self);
    fn list_packages(&mut self);
    fn list_databases(&mut self, package: &str);
    fn pull_database(&mut self, package: &str, path: &str);
}

impl FileFieldsState {
    /// React's package filter: case-insensitive substring, soft (no hard drop
    /// of the current choice).
    pub fn filtered_packages(&self) -> Vec<&AdbPackage> {
        if self.package_filter.text.is_empty() {
            return self.packages.iter().collect();
        }
        let needle = self.package_filter.text.to_ascii_lowercase();
        self.packages
            .iter()
            .filter(|package| package.package_name.to_ascii_lowercase().contains(&needle))
            .collect()
    }

    /// React's pull-button *visibility*: `selectedPackage && selectedDbPath`.
    /// `pulling` must not unmount the button — it only disables it (D1).
    pub fn has_selection(&self) -> bool {
        !self.selected_package.is_empty() && !self.selected_db_path.is_empty()
    }

    /// Whether a pull press should be staged (in-flight pulls are ignored).
    pub fn can_pull(&self) -> bool {
        self.has_selection() && !self.pulling
    }

    /// Translate a press into state changes plus a host-port call.
    pub fn handle_action(&mut self, action: FileFieldsAction, port: &mut dyn FileFieldsPort) {
        match action {
            FileFieldsAction::PickPath => port.pick_path(),
            FileFieldsAction::ToggleAdb => {
                let next = !self.adb_mode;
                self.adb_mode = next;
                if next && self.packages.is_empty() {
                    self.loading_packages = true;
                    self.error.clear();
                    port.list_packages();
                }
            }
            FileFieldsAction::ToggleSelect(which) => self.open_select = which,
            FileFieldsAction::SelectPackage(package) => {
                self.selected_package = package.clone();
                self.selected_db_path.clear();
                self.databases.clear();
                self.open_select = None;
                if package.is_empty() {
                    return;
                }
                self.loading_databases = true;
                self.error.clear();
                port.list_databases(&package);
            }
            FileFieldsAction::SelectDatabase(path) => {
                self.selected_db_path = path;
                self.open_select = None;
            }
            FileFieldsAction::Pull => {
                if !self.can_pull() {
                    return;
                }
                self.pulling = true;
                self.error.clear();
                self.success.clear();
                port.pull_database(&self.selected_package, &self.selected_db_path);
            }
        }
    }

    /// Apply one host answer and return the change the form must make.
    pub fn apply(&mut self, event: FileFieldsEvent) -> Vec<FileFieldsOutput> {
        match event {
            FileFieldsEvent::PackagesLoaded(result) => {
                self.loading_packages = false;
                match result {
                    Ok(packages) => {
                        self.packages = packages;
                        if self.packages.is_empty() {
                            self.error = t("newConn.adbNoPackages").to_owned();
                        }
                    }
                    Err(message) => self.error = message,
                }
                Vec::new()
            }
            FileFieldsEvent::DatabasesLoaded(result) => {
                self.loading_databases = false;
                match result {
                    Ok(databases) => {
                        self.databases = databases;
                        if self.databases.is_empty() {
                            self.error = t("newConn.adbNoDatabases").to_owned();
                        }
                    }
                    Err(message) => self.error = message,
                }
                Vec::new()
            }
            FileFieldsEvent::DatabasePulled(result) => {
                self.pulling = false;
                match result {
                    Ok(Some(saved)) => {
                        self.success = t("newConn.adbPullSuccess").to_owned();
                        vec![FileFieldsOutput::SetDatabase(saved)]
                    }
                    Ok(None) => Vec::new(),
                    Err(message) => {
                        self.error = format!("{}: {}", t("newConn.adbPullFailed"), message);
                        Vec::new()
                    }
                }
            }
            FileFieldsEvent::PathPicked(path) => path
                .map(|path| vec![FileFieldsOutput::SetDatabase(path)])
                .unwrap_or_default(),
        }
    }
}

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, FileFieldsAction) + 'static>;

/// Builder for the field group. `S` owns the two text edits and the host port.
pub struct FileConnectionFields<'a, S: 'static> {
    state: &'a FileFieldsState,
    database: &'a TextEdit,
    database_error: &'a str,
    filter_edit: Option<EditFn<S>>,
    database_edit: Option<EditFn<S>>,
    on_action: Option<ActionFn<S>>,
}

impl<'a, S: 'static> FileConnectionFields<'a, S> {
    pub fn new(
        state: &'a FileFieldsState,
        database: &'a TextEdit,
        database_error: &'a str,
    ) -> Self {
        Self {
            state,
            database,
            database_error,
            filter_edit: None,
            database_edit: None,
            on_action: None,
        }
    }

    crate::ui::callbacks! {
        filter_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        database_edit<'b>(&'b mut S) -> &'b mut TextEdit;
        on_action(&mut S, FileFieldsAction);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let state = self.state;
        let database = self.database;
        let database_error = self.database_error;
        let filter_edit = self.filter_edit.clone();
        let database_edit = self.database_edit.clone();
        let on_action = self.on_action.clone();
        let act = |action: FileFieldsAction| {
            let callback = on_action.clone();
            move |s: &mut S| {
                if let Some(cb) = &callback {
                    cb(s, action.clone());
                }
            }
        };

        let mut path = PathInput::new("new-conn-db-file-path", database)
            .placeholder("/path/to/db.sqlite")
            .error(!database_error.is_empty())
            .label(t("newConn.dbFilePath"))
            .on_browse(act(FileFieldsAction::PickPath));
        if let Some(edit) = database_edit {
            path = path.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
        }
        let mut path_block = layout::stack("new-conn-db-file-path-block", 4.0)
            .child(
                Label::new("new-conn-db-file-path-label", t("newConn.dbFilePath"))
                    .required(true)
                    .build(dark),
            )
            .child(path.build(dark));
        if !database_error.is_empty() {
            path_block = path_block.child(
                typography::error_caption(k, database_error)
                    .key("new-conn-db-file-path-error")
                    .wrap(),
            );
        }

        let mut root = layout::stack("new-conn-file-fields", 12.0)
            .child(path_block)
            .child(
                Checkbox::new("new-conn-adb-mode", state.adb_mode)
                    .label(t("newConn.adbMode"))
                    .on_toggle(act(FileFieldsAction::ToggleAdb))
                    .build(&k),
            );

        if !state.adb_mode {
            return root;
        }
        root = root.child(
            layout::stack("new-conn-adb-panel", 12.0)
                .child(build_package_section(
                    state,
                    filter_edit.as_ref(),
                    &on_action,
                    dark,
                    layer,
                ))
                .child(build_database_section(state, &on_action, dark, layer)),
        );
        if state.has_selection() {
            let label = if state.pulling {
                t("newConn.adbPulling")
            } else {
                t("newConn.adbPull")
            };
            root = root.child(
                crate::ui::button::regular(label, rune_kit::ButtonVariant::Contrast)
                    .disabled(state.pulling)
                    .build_keyed(&k, "new-conn-adb-pull")
                    .on_press(act(FileFieldsAction::Pull)),
            );
        }
        if !state.error.is_empty() {
            root = root.child(
                typography::error_caption(k, state.error.clone())
                    .key("new-conn-adb-error")
                    .wrap(),
            );
        }
        if !state.success.is_empty() {
            root = root.child(
                k.success_text(state.success.clone(), k.ty.text_xsmall)
                    .key("new-conn-adb-success")
                    .wrap(),
            );
        }
        root
    }
}

fn build_package_section<S: 'static>(
    state: &FileFieldsState,
    filter_edit: Option<&EditFn<S>>,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    let filter_value = TextEdit::new(state.package_filter.text.clone());
    let mut filter = TextField::new("new-conn-adb-package-filter", &filter_value)
        .height(32.0)
        .pad_x(10.0)
        .radius(k.radius.sm)
        .placeholder(t("newConn.adbSearchPackage"));
    if let Some(edit) = filter_edit {
        let edit = edit.clone();
        filter = filter.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
    }
    let section = layout::stack("new-conn-adb-package-section", 4.0)
        .child(Label::new("new-conn-adb-package-label", t("newConn.adbSelectPackage")).build(dark))
        .child(filter.build(dark));
    if state.loading_packages {
        return section.child(
            typography::caption(k, t("newConn.adbLoadingPackages"))
                .key("new-conn-adb-loading-packages"),
        );
    }
    let packages = state.filtered_packages();
    let choices = packages
        .iter()
        .map(|item| (&item.package_name, &item.package_name));
    let select = super::shared::action_select(
        Select::from_pairs("new-conn-adb-package", choices).current(Some(&state.selected_package)),
        state.open_select,
        FileSelect::Package,
        on_action,
        FileFieldsAction::ToggleSelect,
        |value| Some(FileFieldsAction::SelectPackage(value.to_owned())),
    );
    section.child(select.build(&k, layer))
}

fn build_database_section<S: 'static>(
    state: &FileFieldsState,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    if state.selected_package.is_empty() {
        return row().key("new-conn-adb-database-section").h(0.0);
    }
    let section = layout::stack("new-conn-adb-database-section", 4.0).child(
        Label::new(
            "new-conn-adb-database-label",
            t("newConn.adbSelectDatabase"),
        )
        .build(dark),
    );
    if state.loading_databases {
        return section.child(
            typography::caption(k, t("newConn.adbLoadingDatabases"))
                .key("new-conn-adb-loading-databases"),
        );
    }
    let choices = state
        .databases
        .iter()
        .map(|db| (&db.path, format!("{} ({})", db.name, db.path)));
    let select = super::shared::action_select(
        Select::from_pairs("new-conn-adb-database", choices).current(Some(&state.selected_db_path)),
        state.open_select,
        FileSelect::Database,
        on_action,
        FileFieldsAction::ToggleSelect,
        |value| Some(FileFieldsAction::SelectDatabase(value.to_owned())),
    );
    section.child(select.build(&k, layer))
}
