//! AppState method implementations.

#![allow(unused_imports)]
use crate::constants::*;
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::state_def::*;
use crate::types::{Section, TableView, Tool};
use crate::views::{next_connection, workflow_yaml};
use crate::{icons, splitter};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DesktopAdapter, MemoryWorkspace, ProgressSnapshot, QueryApi, Setting,
    SettingsApi, TabKind, TablePage, Tabs, UnimplementedAdapter, Workflow, WorkflowStepResult,
    WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::tok::{self, type_};
use rune::{
    col, oklch, row, text, text_input, App, AppSpec, Color, Cx, El, FileDialogOptions,
    FileDialogResult, Ime, Key, KeyEvent, TextEdit, Titlebar, Tx,
};

/// Dialog-local drafts of non-secret fields. Passwords never enter this cache
/// or cross from one engine to another.
pub(crate) struct ConnectionFormSnapshot {
    name: String,
    address: String,
    database: String,
    username: String,
}

/// Identity of the real table visible when the user asked for a destination.
/// A table label alone is not unique across tabs, connections or reopens.
#[derive(PartialEq, Eq)]
struct ExportPickerOwner {
    connection: String,
    session_generation: u32,
    read_generation: u32,
    tab: u32,
    table: String,
}

impl ExportPickerOwner {
    fn capture(state: &AppState) -> Option<Self> {
        let tab = state.tabs.selected()?;
        if tab.kind != TabKind::Table
            || tab.title != state.grid.table_label()
            || !state.grid.has_page()
            || state.connect_loading.is_some()
            || state.table_loading.is_some()
            || state.table_read_error.is_some()
        {
            return None;
        }
        Some(Self {
            connection: state.desktop_connection.clone()?,
            session_generation: state.navigator_value_search_session_generation?,
            read_generation: state.read_generation,
            tab: tab.id,
            table: tab.title.clone(),
        })
    }
}

pub(crate) struct ConnectionEdit {
    pub(crate) options: datazen_ui_api::SavedConnectionOptions,
    pub(crate) advanced_open: bool,
    pub(crate) revealed_probe: Option<u64>,
    pub(crate) revealed_error: Option<String>,
    pub(crate) open_select:
        Option<crate::components::connection::connection_advanced_settings::SelectKind>,
    id: String,
    token: String,
    origin: String,
    ring: bool,
}

pub(crate) struct ConnectionRename {
    id: String,
    token: Option<String>,
    pub(crate) name: TextEdit,
    pub(crate) error: Option<String>,
}

impl ConnectionRename {
    pub(crate) fn can_save(&self) -> bool {
        self.token.is_some()
    }
}

impl AppState {
    pub(crate) fn can_start_connection_rename(&self, id: &str) -> bool {
        self.active == crate::Section::Connections
            && !self.connection_dialog_open
            && !self.import_dialog_open
            && self.connection_rename.is_none()
            && self.connect_loading.is_none()
            && !self.connection_is_open(id)
            && !crate::views::navigator_saved_delete::in_flight(self)
            && self.desktop.supports_connection_rename()
            && self
                .desktop_connections
                .as_ref()
                .is_some_and(|rows| rows.iter().filter(|row| row.id == id).count() == 1)
    }

    pub(crate) fn start_connection_rename(&mut self, id: &str) {
        if !self.can_start_connection_rename(id) {
            return;
        }
        let (name, token, error) = match self.desktop.begin_saved_connection_rename(id) {
            Ok((name, token)) => (name, Some(token), None),
            Err(error) => (String::new(), None, Some(error)),
        };
        self.connection_rename = Some(ConnectionRename {
            id: id.to_owned(),
            token,
            name: TextEdit::new(name),
            error,
        });
    }

    pub(crate) fn cancel_connection_rename(&mut self) {
        if let Some(draft) = self.connection_rename.take() {
            if let Some(token) = draft.token.as_deref() {
                self.desktop
                    .cancel_saved_connection_rename(&draft.id, token);
            }
        }
    }

    pub(crate) fn save_connection_rename(&mut self) {
        let Some(draft) = self.connection_rename.as_ref() else {
            return;
        };
        let Some(token) = draft.token.as_deref() else {
            return;
        };
        let id = draft.id.clone();
        let token = token.to_owned();
        let name = draft.name.text.trim().to_owned();
        if self.active != crate::Section::Connections
            || self.connect_loading.is_some()
            || self.connection_is_open(&id)
            || !self
                .desktop_connections
                .as_ref()
                .is_some_and(|rows| rows.iter().filter(|row| row.id == id).count() == 1)
        {
            self.cancel_connection_rename();
            return;
        }
        let result = if name.is_empty() || name.chars().any(char::is_control) {
            Err("Enter a valid connection name.".into())
        } else if crate::views::navigator_saved_delete::in_flight(self) {
            Err("The saved connection is no longer available for Rename.".into())
        } else {
            self.desktop.rename_saved_connection(&id, &token, &name)
        };
        match result {
            Ok(()) => {
                // Reflect only the confirmed name; a general reload can materialize credentials.
                if let Some(rows) = self.desktop_connections.as_mut() {
                    for row in rows.iter_mut().filter(|row| row.id == id) {
                        row.name = name.clone();
                    }
                }
                self.cancel_connection_rename();
            }
            Err(error) => {
                if let Some(draft) = self.connection_rename.as_mut() {
                    draft.error = Some(error);
                }
            }
        }
    }

    /// The export formats the dialog collects, in cycle order.
    pub const EXPORT_FORMATS: [&'static str; 3] = ["csv", "json", "sql"];

    pub(crate) fn can_edit_saved_connection(&self, id: &str) -> bool {
        !self.connection_dialog_open
            && !self.import_dialog_open
            && self.connection_rename.is_none()
            && self.connect_loading.is_none()
            && !crate::views::navigator_saved_delete::in_flight(self)
            && self.desktop.supports_connection_edit()
            && self
                .desktop_connections
                .as_ref()
                .is_some_and(|rows| rows.iter().filter(|row| row.id == id).count() == 1)
    }

    pub(crate) fn open_saved_connection_edit(&mut self, id: String, origin: String, tx: &mut Tx) {
        if !self.can_edit_saved_connection(&id) {
            return;
        }
        let loaded = self.desktop.begin_saved_connection_edit(&id);
        self.open_connection_dialog();
        match loaded {
            Ok((draft, options, token)) => {
                self.connection_name = TextEdit::new(draft.name);
                self.connection_engine = TextEdit::new(draft.engine);
                self.connection_address = TextEdit::new(draft.address);
                self.connection_port = TextEdit::new(options.port.clone());
                self.connection_username = TextEdit::new(draft.username);
                self.connection_database = TextEdit::new(draft.database);
                self.connection_edit = Some(ConnectionEdit {
                    id,
                    token,
                    options,
                    advanced_open: true,
                    open_select: None,
                    revealed_probe: None,
                    revealed_error: None,
                    origin,
                    ring: tx.by_keys() || tx.focus_visible(),
                });
            }
            Err(error) => {
                self.close_connection_dialog();
                self.show_result_message(crate::ui::result_message::MessageKind::Error, error);
            }
        }
    }

    pub(crate) fn close_connection_dialog_tx(&mut self, tx: &mut Tx) {
        self.restore_connection_editor_focus(tx);
        self.close_connection_dialog();
    }

    pub(crate) fn save_connection_form_tx(&mut self, tx: &mut Tx) {
        let origin = self
            .connection_edit
            .as_ref()
            .map(|edit| (edit.origin.clone(), edit.ring));
        self.save_connection_form();
        if let Some((origin, ring)) = origin.filter(|_| !self.connection_dialog_open) {
            tx.focus(origin, ring || tx.by_keys() || tx.focus_visible());
        }
    }

    fn restore_connection_editor_focus(&self, tx: &mut Tx) {
        if let Some(edit) = &self.connection_edit {
            tx.focus(
                edit.origin.clone(),
                edit.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }

    pub fn open_connection_dialog(&mut self) {
        if self.connection_edit.is_some() {
            return;
        }
        self.connection_dialog_open = true;
        if self.desktop.supports_native_saved_ssh() {
            if let Ok(rows) = self.desktop.native_saved_tunnel_summaries() {
                self.connection_ssh_preset.load_presets(rows);
            }
        }
        self.connection_driver_query = TextEdit::new("");
        self.invalidate_connection_probe();
        self.redis_probe_pending = false;
        self.redis_probe_result = None;
        self.redis_form_options = Default::default();
        self.redis_form_master = TextEdit::new("");
        self.redis_form_nodes = TextEdit::new("");
        self.redis_form_ca = TextEdit::new("");
        self.redis_form_cert = TextEdit::new("");
        self.redis_form_key = TextEdit::new("");
        // A new open is a new body for the dialog base, so its scroll viewport
        // starts at the top (`Dialog::open_epoch`).
        self.connection_dialog_epoch = self.connection_dialog_epoch.wrapping_add(1);
        self.connection_error = None;
        self.connection_name = TextEdit::new(String::new());
        self.connection_engine = TextEdit::new(String::new());
        self.connection_address = TextEdit::new(String::new());
        self.connection_username = TextEdit::new(String::new());
        self.connection_password = TextEdit::new(String::new());
        self.connection_database = TextEdit::new(String::new());
        self.connection_form_snapshots.clear();
        if let Some(port) = self.desktop.default_connection_port("postgresql") {
            self.connection_engine = TextEdit::new("postgresql");
            self.connection_address = TextEdit::new(format!("127.0.0.1:{port}"));
        }
        self.connection_ssh_enabled = false;
        self.connection_ssh_host = TextEdit::new(String::new());
        self.connection_ssh_port = TextEdit::new(String::from("22"));
        self.connection_ssh_username = TextEdit::new(String::new());
    }

    pub fn close_connection_dialog(&mut self) {
        self.connection_dialog_open = false;
        self.connection_ssh_preset = Default::default();
        if let Some(edit) = self.connection_edit.take() {
            self.desktop
                .cancel_saved_connection_edit(&edit.id, &edit.token);
        }
        self.invalidate_connection_probe();
        self.connection_error = None;
        self.connection_form_snapshots.clear();
        self.connection_password = TextEdit::new("");
    }

    pub(crate) fn select_connection_form_engine(&mut self, engine: &str) {
        if self.connection_engine.text == engine {
            return;
        }
        self.invalidate_connection_probe();
        if !crate::views::connection_ssh_preset::supported_engine(self, engine) {
            self.connection_ssh_preset.reset_draft();
        }
        if self.connection_edit.is_some() {
            self.switch_saved_connection_engine(engine);
            return;
        }
        // The in-memory demo has no linked engine vocabulary; keep its old
        // immediate form behavior and let the native driver own defaults.
        if self.desktop.available_engines().is_empty() {
            self.connection_engine = TextEdit::new(engine);
            return;
        }
        let previous = self.connection_engine.text.clone();
        let carried_name = self.connection_name.text.clone();
        if !previous.is_empty() {
            self.connection_form_snapshots.insert(
                previous,
                ConnectionFormSnapshot {
                    name: carried_name.clone(),
                    address: self.connection_address.text.clone(),
                    database: self.connection_database.text.clone(),
                    username: self.connection_username.text.clone(),
                },
            );
        }
        let draft = self
            .connection_form_snapshots
            .remove(engine)
            .unwrap_or_else(|| ConnectionFormSnapshot {
                // An unsaved name is harmless and can follow the first switch,
                // but returning to an engine restores its own draft.
                name: carried_name,
                address: self
                    .desktop
                    .default_connection_port(engine)
                    .map(|port| format!("127.0.0.1:{port}"))
                    .unwrap_or_default(),
                database: String::new(),
                username: String::new(),
            });
        self.connection_engine = TextEdit::new(engine);
        self.connection_name = TextEdit::new(draft.name);
        self.connection_address = TextEdit::new(draft.address);
        self.connection_database = TextEdit::new(draft.database);
        self.connection_username = TextEdit::new(draft.username);
        self.connection_password = TextEdit::new("");
        self.connection_error = None;
    }

    fn switch_saved_connection_engine(&mut self, engine: &str) {
        use crate::components::connection::use_connection_form::db_meta;
        use datazen_ui_api::SslMode;

        let Some(edit) = self.connection_edit.as_mut() else {
            return;
        };
        let meta = db_meta(engine);
        let file = self.desktop.connection_uses_file_path(engine);
        let host = if file {
            ""
        } else {
            meta.map_or("127.0.0.1", |meta| meta.default_host)
        };
        let port = self
            .desktop
            .default_connection_port(engine)
            .map(|port| port.to_string())
            .unwrap_or_default();
        self.connection_engine = TextEdit::new(engine);
        self.connection_address = TextEdit::new(host);
        self.connection_port = TextEdit::new(port);
        self.connection_username = TextEdit::new(meta.map_or("", |meta| meta.default_user));
        self.connection_database = TextEdit::new(meta.map_or("", |meta| meta.default_database));
        self.connection_password = TextEdit::new("");
        self.connection_error = None;
        edit.open_select = None;
        edit.options.ssl_mode = match meta.map(|meta| meta.default_ssl_mode) {
            Some("disable") => SslMode::Disable,
            Some("require") => SslMode::Require,
            _ => SslMode::Prefer,
        };
        edit.options.read_only |= meta.is_some_and(|meta| meta.read_only);
        if file || meta.is_some_and(|meta| !meta.supports_ssh) {
            self.connection_ssh_enabled = false;
        }
        self.redis_probe_pending = false;
        self.redis_probe_result = None;
        self.redis_form_options = Default::default();
        self.redis_form_master = TextEdit::new("");
        self.redis_form_nodes = TextEdit::new("");
        self.redis_form_ca = TextEdit::new("");
        self.redis_form_cert = TextEdit::new("");
        self.redis_form_key = TextEdit::new("");
    }

    fn connection_form_draft(&self, engine: String) -> datazen_ui_api::ConnectionDraft {
        datazen_ui_api::ConnectionDraft {
            name: self.connection_name.text.clone(),
            engine,
            address: self.connection_address.text.clone(),
            username: self.connection_username.text.trim().to_owned(),
            password: self.connection_password.text.clone(),
            database: self.connection_database.text.trim().to_owned(),
        }
    }

    fn redis_connection_form_options(&self) -> datazen_ui_api::native_kv::RedisConnectionOptions {
        let mut options = self.redis_form_options.clone();
        options.sentinel_master = self.redis_form_master.text.clone();
        options.nodes = self.redis_form_nodes.text.clone();
        options.tls_ca = self.redis_form_ca.text.clone();
        options.tls_cert = self.redis_form_cert.text.clone();
        options.tls_key = self.redis_form_key.text.clone();
        options
    }

    pub(crate) fn test_connection_form(&mut self) {
        if !self.connection_dialog_open {
            return;
        }
        let engine = self.connection_engine.text.trim().to_owned();
        if engine == "redis" {
            self.test_redis_connection_form();
            return;
        }
        if self.connection_probe_pending {
            return;
        }
        self.invalidate_connection_probe();
        if self.connection_ssh_enabled {
            self.connection_probe_result =
                Some(Err(datazen_ui_api::ConnectionProbeError::TunnelUnavailable));
            return;
        }
        let draft = self.connection_form_draft(engine);
        let result = if self.connection_ssh_preset.needs_preset() {
            let Some(tunnel) = self.connection_ssh_preset.inline_draft(String::new()) else {
                self.connection_probe_result =
                    Some(Err(datazen_ui_api::ConnectionProbeError::TunnelUnavailable));
                return;
            };
            let edited = self.connection_edit.as_ref().map(|edit| {
                let mut options = edit.options.clone();
                options.port.clone_from(&self.connection_port.text);
                options.tunnel_preset = None;
                (edit.id.as_str(), edit.token.as_str(), options)
            });
            self.desktop.begin_inline_connection_probe(
                self.connection_probe_id,
                &draft,
                edited
                    .as_ref()
                    .map(|(id, token, options)| (*id, *token, options)),
                tunnel,
            )
        } else if let Some(edit) = &self.connection_edit {
            let mut options = edit.options.clone();
            options.port.clone_from(&self.connection_port.text);
            options.tunnel_preset = self.connection_ssh_preset.selected_id().map(str::to_owned);
            self.desktop.begin_saved_connection_probe(
                self.connection_probe_id,
                &edit.id,
                &edit.token,
                &draft,
                &options,
            )
        } else if let Some(preset) = self.connection_ssh_preset.selected_id() {
            self.desktop
                .begin_tunneled_connection_probe(self.connection_probe_id, &draft, preset)
        } else {
            self.desktop
                .begin_connection_probe(self.connection_probe_id, &draft)
        };
        match result {
            Ok(()) => self.connection_probe_pending = true,
            Err(error) => self.connection_probe_result = Some(Err(error)),
        }
    }

    pub(crate) fn invalidate_connection_probe(&mut self) {
        self.connection_probe_id = self.connection_probe_id.wrapping_add(1);
        self.connection_probe_pending = false;
        self.connection_probe_result = None;
    }

    fn test_redis_connection_form(&mut self) {
        if !self.connection_dialog_open
            || self.redis_probe_pending
            || self.connection_engine.text.trim() != "redis"
        {
            return;
        }
        let mut draft = self.connection_form_draft("redis".into());
        let port = self.connection_port.text.trim();
        if self.connection_edit.is_some() && !port.is_empty() {
            // The dedicated Redis draft probe still accepts a combined endpoint.
            draft.address.push(':');
            draft.address.push_str(port);
        }
        let options = self.redis_connection_form_options();
        self.redis_probe_result = None;
        match self
            .desktop
            .begin_redis_probe(self.connection_dialog_epoch, &draft, &options)
        {
            Ok(()) => self.redis_probe_pending = true,
            Err(_) => {
                self.redis_probe_result = Some(Err(
                    "Unable to test Redis. Check the address, topology and TLS fields.".into(),
                ))
            }
        }
    }

    pub fn save_connection_form(&mut self) {
        // E5: the engines the host links are the form's whitelist — the
        // registry's own admission ("linked means offered"). A host that
        // answers none is the demo process: the memory port's own default
        // engine applies, and its rules take the save.
        let engines = self.desktop.available_engines();
        let engine = self.connection_engine.text.trim().to_owned();
        let engine = if engine.is_empty() {
            if engines.is_empty() {
                "postgres".to_owned()
            } else {
                self.connection_error = Some(format!(
                    "an engine is required — the host links {}",
                    engines.join(", ")
                ));
                return;
            }
        } else {
            engine
        };
        if !engines.is_empty() && !engines.contains(&engine) {
            self.connection_error = Some(format!(
                "the host links {} — '{engine}' is not among them",
                engines.join(", ")
            ));
            return;
        }
        let edited_id = self.connection_edit.as_ref().map(|edit| edit.id.clone());
        let retire_active = edited_id
            .as_deref()
            .is_some_and(|id| self.connection_is_open(id));
        if retire_active && (!self.sql_disconnect_idle() || !self.kv_can_leave()) {
            self.connection_error =
                Some(crate::i18n::with_language(self.builtin_language(), || {
                    crate::i18n::t("newConn.nativeFinishWorkBeforeSaving").to_owned()
                }));
            return;
        }
        let draft = self.connection_form_draft(engine);
        let result = if self.connection_ssh_preset.needs_preset() {
            let Some(tunnel) = self.connection_ssh_preset.inline_draft(String::new()) else {
                self.connection_error =
                    Some(crate::i18n::with_language(self.builtin_language(), || {
                        crate::i18n::t("newConn.nativeInlineTunnelInvalid").to_owned()
                    }));
                return;
            };
            let edited = self.connection_edit.as_ref().map(|edit| {
                let mut options = edit.options.clone();
                options.port.clone_from(&self.connection_port.text);
                options.tunnel_preset = None;
                (edit.id.as_str(), edit.token.as_str(), options)
            });
            self.desktop.save_connection_with_inline_tunnel(
                &draft,
                edited
                    .as_ref()
                    .map(|(id, token, options)| (*id, *token, options)),
                tunnel,
            )
        } else if let Some(edit) = self.connection_edit.as_ref() {
            let mut options = edit.options.clone();
            options.port.clone_from(&self.connection_port.text);
            options.tunnel_preset = self.connection_ssh_preset.selected_id().map(str::to_owned);
            self.desktop
                .save_saved_connection_edit(&edit.id, &edit.token, &draft, &options)
        } else if let Some(preset) = self.connection_ssh_preset.selected_id() {
            self.desktop
                .save_connection_with_tunnel_preset(&draft, preset)
        } else if draft.engine == "redis" && engines.iter().any(|e| e == "redis") {
            let options = self.redis_connection_form_options();
            self.desktop.save_redis_connection(&draft, &options)
        } else {
            self.desktop.save_connection(&draft)
        };
        let saved = match result {
            Ok(()) => Ok(true),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.connection_edit.is_none() => {
                self.workspace.save_connection(&draft).map(|()| false)
            }
            Err(error) => Err(error),
        };
        match saved {
            Ok(saved_on_desktop) => {
                self.close_connection_dialog();
                self.connection_name = TextEdit::new(String::new());
                self.connection_engine = TextEdit::new(String::new());
                self.connection_address = TextEdit::new(String::new());
                self.connection_username = TextEdit::new(String::new());
                self.connection_password = TextEdit::new(String::new());
                self.connection_database = TextEdit::new(String::new());
                self.connection_ssh_enabled = false;
                self.connection_ssh_host = TextEdit::new(String::new());
                self.connection_ssh_port = TextEdit::new(String::from("22"));
                self.connection_ssh_username = TextEdit::new(String::new());
                if let Some(id) = edited_id.as_deref() {
                    self.forget_parked_redis(id);
                }
                if retire_active {
                    self.clear_disconnected_workspace();
                }
                if saved_on_desktop {
                    // Refresh the redacted list, without opening a session.
                    // A list failure is independent of the committed save.
                    self.sync_desktop_connections();
                }
            }
            Err(error) => self.connection_error = Some(error),
        }
    }
    pub fn open_import_dialog(&mut self) {
        use crate::components::connection::connection_share_dialog::ImportSource;
        crate::views::navigator::connection_export_live::open_import(
            self,
            ImportSource::File,
            "import-connections",
        );
    }

    pub fn close_import_dialog(&mut self) {
        crate::views::navigator::connection_export_live::close_import(self);
    }

    /// The outbound foreign key of the focused cell's column (T5), with the
    /// column's own pairing index. E1: the key list is the structure
    /// cache's foreign-key segment — the job's answer, never a live read.
    pub fn export_format(&self) -> &'static str {
        Self::EXPORT_FORMATS[(self.export_format_index as usize) % Self::EXPORT_FORMATS.len()]
    }
    pub fn cycle_export_format(&mut self) {
        self.export_format_index =
            (self.export_format_index + 1) % Self::EXPORT_FORMATS.len() as u32;
    }

    /// Ask for an export job id (N11): the host's export first, the memory
    /// port's when the host has none. A missing range gets no job.
    /// T2: the save path is picked first; the answer in `export_answered`
    /// starts the job only for an explicit destination and a still-current table.
    pub fn begin_export_form(&mut self, tx: &mut Tx) {
        // An empty registry denotes the memory port. A real host must have a
        // loaded and selected table; never manufacture its scope from a label.
        let owner = if self.desktop.available_engines().is_empty() {
            None
        } else {
            let Some(owner) = ExportPickerOwner::capture(self) else {
                self.export_error =
                    Some("Open a table before choosing an export destination.".into());
                return;
            };
            Some(owner)
        };
        let table = self.grid.table_label().to_owned();
        let format = self.export_format().to_owned();
        let range = self.export_range.text.trim().to_owned();
        let options = FileDialogOptions {
            title: format!("Export {table} as {format}"),
            file_name: Some(format!("export-{table}.{format}")),
            ..Default::default()
        }
        .filter(
            if format == "csv" {
                "CSV files"
            } else {
                "JSON files"
            },
            &[format.as_str()],
        );
        tx.save_file(options, move |state: &mut AppState, result, _| {
            if matches!(&result, Ok(Some(_)))
                && owner.is_some()
                && ExportPickerOwner::capture(state).as_ref() != owner.as_ref()
            {
                state.export_error = Some("The source table changed; nothing was written.".into());
                return;
            }
            state.export_answered(table, format, range, result);
        });
    }
    fn export_answered(
        &mut self,
        table: String,
        format: String,
        range: String,
        result: FileDialogResult,
    ) {
        let path = match result {
            Ok(Some(path)) if path.is_absolute() => path,
            Ok(Some(_)) => {
                self.export_error = Some("Choose an absolute export destination.".into());
                return;
            }
            Ok(None) => {
                self.export_job = None;
                self.export_error = Some("the export was cancelled; nothing was written".into());
                return;
            }
            Err(_) => {
                // An interactive Export never implies consent to a different
                // destination just because the platform dialog couldn't open.
                self.export_error =
                    Some("The save dialog is unavailable; nothing was written.".into());
                return;
            }
        };
        let Some(path) = path.to_str() else {
            self.export_error = Some("The export destination cannot be represented.".into());
            return;
        };
        let started = self
            .desktop
            .start_export(&table, &format, &range, Some(path));
        let job = match started {
            Ok(job) => Some(job),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                self.workspace.start_export(&format, &range).ok()
            }
            Err(error) => {
                self.export_job = None;
                self.export_error = Some(error);
                return;
            }
        };
        match job {
            Some(job) => {
                self.export_job = Some(job);
                self.export_error = None;
                self.export_snapshot = self.job_progress(job);
            }
            None => {
                self.export_job = None;
                self.export_error = Some("the export was not accepted".into());
            }
        }
    }

    /// One job's progress: the host's if it owns the job, the port's
    /// otherwise (N11).
    pub fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot> {
        if let Some(snapshot) = self.desktop.host_job_progress(job) {
            return Some(snapshot);
        }
        self.workspace.job_progress(job)
    }

    /// Pull one progress snapshot. No streaming, no polling.
    pub fn refresh_export_progress(&mut self) {
        if let Some(job) = self.export_job {
            self.export_snapshot = self.job_progress(job);
        }
    }
}
