//! AppState method implementations.

use crate::components::connection::connection_defaults::{db_meta, DEFAULT_ENGINE, LOOPBACK};
use crate::state_def::{AppState, KvDraft, ProbeState};
use datazen_ui_api::native_kv::WORKBENCH_ENGINE;
use datazen_ui_api::ports::ConnectionDriverCatalogStatus;
use datazen_ui_api::{
    ConnectionMutationStart, ProgressSnapshot, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{FileDialogOptions, FileDialogResult, TextEdit, Tx};

/// Dialog-local drafts of non-secret fields. Passwords never enter this cache
/// or cross from one engine to another. The host lives in `address` and the
/// port in `port` — the join happens only when a draft leaves the form
/// (see [`AppState::connection_form_draft`]).
pub(crate) struct ConnectionFormSnapshot {
    name: String,
    address: String,
    port: String,
    database: String,
    username: String,
}

pub(crate) const SETTINGS_EXPORT_UNAVAILABLE: &str = "Table export is unavailable in this host.";

fn export_picker_owner(state: &AppState) -> Option<(datazen_ui_api::native_grid_export::Page, u32)> {
    crate::data_grid::native_export::displayed_page(state)
        .filter(|(page, _)| page.table == state.grid.table_label())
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

/// One dialog owns its create request. An unknown response is deliberately
/// distinct from a rejected write: the same modal cannot blindly submit again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ConnectionSaveState {
    #[default]
    Idle,
    Pending(u64),
    Unconfirmed,
}

impl ConnectionSaveState {
    pub(crate) fn can_submit(self) -> bool {
        self == Self::Idle
    }
}

pub(crate) struct ConnectionRename {
    id: String,
    request_id: u64,
    pub(crate) pending: bool,
    token: Option<String>,
    pub(crate) name: TextEdit,
    pub(crate) error: Option<String>,
}

impl ConnectionRename {
    pub(crate) fn can_save(&self) -> bool {
        self.token.is_some() && !self.pending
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
            && self.unique_desktop_profile(id).is_some()
    }

    pub(crate) fn start_connection_rename(&mut self, id: &str) {
        if !self.can_start_connection_rename(id) {
            return;
        }
        let request_id = self.next_connection_mutation_id();
        self.connection_rename = Some(ConnectionRename {
            id: id.to_owned(),
            request_id,
            pending: true,
            token: None,
            name: TextEdit::new(""),
            error: None,
        });
        if let ConnectionMutationStart::Complete(result) =
            self.desktop.start_connection_rename(request_id, id)
        {
            self.complete_connection_rename_load(request_id, id, result);
        }
    }

    pub(crate) fn complete_connection_rename_load(
        &mut self,
        request_id: u64,
        id: &str,
        result: Result<(String, String), String>,
    ) {
        let Some(draft) = self.connection_rename.as_mut().filter(|draft| {
            draft.request_id == request_id
                && draft.id == id
                && draft.pending
                && draft.token.is_none()
        }) else {
            if let Ok((_, token)) = result {
                self.desktop.cancel_saved_connection_rename(id, &token);
            }
            return;
        };
        draft.pending = false;
        match result {
            Ok((name, token)) => {
                draft.name = TextEdit::new(name);
                draft.token = Some(token);
            }
            Err(error) => draft.error = Some(error),
        }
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
        if !draft.can_save() {
            return;
        }
        let Some(token) = draft.token.as_deref() else {
            return;
        };
        let id = draft.id.clone();
        let token = token.to_owned();
        let name = draft.name.text.trim().to_owned();
        if self.active != crate::Section::Connections
            || self.connect_loading.is_some()
            || self.connection_is_open(&id)
            || self.unique_desktop_profile(&id).is_none()
        {
            self.cancel_connection_rename();
            return;
        }
        let validation = if name.is_empty() || name.chars().any(char::is_control) {
            Err("Enter a valid connection name.".into())
        } else if crate::views::navigator_saved_delete::in_flight(self) {
            Err("The saved connection is no longer available for Rename.".into())
        } else {
            Ok(())
        };
        let request_id = self.next_connection_mutation_id();
        if let Some(draft) = self.connection_rename.as_mut() {
            draft.request_id = request_id;
            draft.pending = true;
            draft.error = None;
        }
        let result = validation.map_or_else(
            |error| ConnectionMutationStart::Complete(Err(error)),
            |()| {
                self.desktop
                    .submit_connection_rename(request_id, &id, &token, &name)
            },
        );
        if let ConnectionMutationStart::Complete(result) = result {
            self.complete_connection_rename_save(request_id, &id, name, result);
        }
    }

    pub(crate) fn complete_connection_rename_save(
        &mut self,
        request_id: u64,
        id: &str,
        name: String,
        result: Result<(), String>,
    ) {
        let Some(draft) = self.connection_rename.as_mut().filter(|draft| {
            draft.request_id == request_id
                && draft.id == id
                && draft.pending
                && draft.token.is_some()
        }) else {
            if result.is_ok() {
                self.refresh_connections_after_mutation();
            }
            return;
        };
        draft.pending = false;
        match result {
            Ok(()) => {
                // Reflect only the confirmed name; a general reload can materialize credentials.
                if let Some(rows) = self.desktop_connections.as_mut() {
                    for row in rows.iter_mut().filter(|row| row.id == id) {
                        row.name.clone_from(&name);
                    }
                }
                self.cancel_connection_rename();
            }
            Err(error) => draft.error = Some(error),
        }
    }

    fn next_connection_mutation_id(&mut self) -> u64 {
        self.connection_mutation_id = self.connection_mutation_id.wrapping_add(1);
        self.connection_mutation_id
    }

    /// Keep an unrelated open modal while reconciling an already committed
    /// async mutation after its original dialog was retired.
    fn refresh_connections_after_mutation(&mut self) {
        if !self.desktop.refresh_connection_list() {
            let rows = self.desktop.list_connections();
            self.apply_connection_list(rows);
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
            && self.unique_desktop_profile(id).is_some()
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
        self.connection_save = ConnectionSaveState::Idle;
        if self.desktop.supports_native_saved_ssh() {
            if let Ok(rows) = self.desktop.native_saved_tunnel_summaries() {
                self.connection_ssh_preset.load_presets(rows);
            }
        }
        self.connection_driver_query = TextEdit::new("");
        self.invalidate_connection_probe();
        self.kv_draft = KvDraft::default();
        // A new open is a new body for the dialog base, so its scroll viewport
        // starts at the top (`Dialog::open_epoch`).
        self.connection_dialog_epoch = self.connection_dialog_epoch.wrapping_add(1);
        self.connection_error = None;
        self.connection_name = TextEdit::new(String::new());
        self.connection_engine = TextEdit::new(String::new());
        self.connection_address = TextEdit::new(String::new());
        self.connection_port = TextEdit::new(String::new());
        self.connection_username = TextEdit::new(String::new());
        self.connection_password = TextEdit::new(String::new());
        self.connection_database = TextEdit::new(String::new());
        self.connection_form_snapshots.clear();
        self.desktop
            .set_connection_driver_catalog_scope(Some(self.connection_dialog_epoch));
        if let Some(port) = self.desktop.default_connection_port(DEFAULT_ENGINE) {
            self.connection_engine = TextEdit::new(DEFAULT_ENGINE);
            self.connection_address = TextEdit::new(LOOPBACK.to_owned());
            self.connection_port = TextEdit::new(port.to_string());
        }
    }

    pub fn close_connection_dialog(&mut self) {
        self.connection_dialog_open = false;
        self.desktop.set_connection_driver_catalog_scope(None);
        self.connection_save = ConnectionSaveState::Idle;
        self.kv_draft = KvDraft::default();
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

    pub(crate) fn connection_form_can_submit(&self) -> bool {
        self.connection_save.can_submit()
            && self.desktop.connection_driver_catalog_status()
                == ConnectionDriverCatalogStatus::Ready
    }

    pub(crate) fn retry_connection_driver_catalog(&mut self) {
        if self.connection_dialog_open
            && self.connection_edit.is_none()
            && self.desktop.connection_driver_catalog_status()
                == ConnectionDriverCatalogStatus::Failed
        {
            self.desktop
                .set_connection_driver_catalog_scope(Some(self.connection_dialog_epoch));
        }
    }

    pub(crate) fn connection_driver_catalog_updated(&mut self, epoch: u64) {
        // A catalog may arrive after the window is opened. Only initialize
        // the default when the user has not yet entered another draft.
        if self.connection_dialog_open
            && self.connection_dialog_epoch == epoch
            && self.connection_edit.is_none()
            && self.connection_engine.text.is_empty()
            && self.connection_address.text.is_empty()
            && self.connection_port.text.is_empty()
            && self.connection_username.text.is_empty()
            && self.connection_password.text.is_empty()
            && self.connection_database.text.is_empty()
            && self
                .desktop
                .default_connection_port(DEFAULT_ENGINE)
                .is_some()
        {
            self.select_connection_form_engine(DEFAULT_ENGINE);
        }
    }

    pub(crate) fn select_connection_form_engine(&mut self, engine: &str) {
        if !self.connection_save.can_submit() || self.connection_engine.text == engine {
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
        let engines = self.desktop.available_engines();
        if !engines.iter().any(|available| available == engine) {
            if engines.is_empty() && self.demo_fallback_allowed() {
                self.connection_engine = TextEdit::new(engine);
            }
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
                    port: self.connection_port.text.clone(),
                    database: self.connection_database.text.clone(),
                    username: self.connection_username.text.clone(),
                },
            );
        }
        // An engine never visited starts from its own endpoint defaults; one
        // without a TCP default keeps both endpoint fields empty.
        let default_endpoint = match self.desktop.default_connection_port(engine) {
            Some(port) => (LOOPBACK.to_owned(), port.to_string()),
            None => (String::new(), String::new()),
        };
        let draft = self
            .connection_form_snapshots
            .remove(engine)
            .unwrap_or_else(|| ConnectionFormSnapshot {
                // An unsaved name is harmless and can follow the first switch,
                // but returning to an engine restores its own draft.
                name: carried_name,
                address: default_endpoint.0,
                port: default_endpoint.1,
                database: String::new(),
                username: String::new(),
            });
        self.connection_engine = TextEdit::new(engine);
        self.connection_name = TextEdit::new(draft.name);
        self.connection_address = TextEdit::new(draft.address);
        self.connection_port = TextEdit::new(draft.port);
        self.connection_database = TextEdit::new(draft.database);
        self.connection_username = TextEdit::new(draft.username);
        self.connection_password = TextEdit::new("");
        self.connection_error = None;
    }

    fn switch_saved_connection_engine(&mut self, engine: &str) {
        use datazen_ui_api::SslMode;

        let Some(edit) = self.connection_edit.as_mut() else {
            return;
        };
        let meta = db_meta(engine);
        let file = self.desktop.connection_uses_file_path(engine);
        let host = if file {
            ""
        } else {
            meta.map_or(LOOPBACK, |meta| meta.default_host)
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
        self.kv_draft = KvDraft::default();
    }

    fn connection_form_draft(&self, engine: String) -> datazen_ui_api::ConnectionDraft {
        // The unsaved form owns the port in its own field (React's standard
        // form); the wire contract carries it inside the address ("host" or
        // "host:port"), so the new-connection draft joins the two here. A
        // saved-connection edit passes its port separately through the options.
        let mut address = self.connection_address.text.trim().to_owned();
        // A visible default port does not turn a missing host into an
        // invalid pseudo-address; preserve the port's actual MissingAddress
        // admission (and reject an empty network save before driver access).
        if self.connection_edit.is_none()
            && !address.is_empty()
            && !self.connection_port.text.trim().is_empty()
        {
            address.push(':');
            address.push_str(self.connection_port.text.trim());
        }
        datazen_ui_api::ConnectionDraft {
            name: self.connection_name.text.clone(),
            engine,
            address,
            username: self.connection_username.text.trim().to_owned(),
            password: self.connection_password.text.clone(),
            database: self.connection_database.text.trim().to_owned(),
        }
    }

    pub(crate) fn test_connection_form(&mut self) {
        if !self.connection_dialog_open || !self.connection_form_can_submit() {
            return;
        }
        let engine = self.connection_engine.text.trim().to_owned();
        if engine == WORKBENCH_ENGINE {
            self.test_redis_connection_form();
            return;
        }
        if self.connection_probe == ProbeState::Pending {
            return;
        }
        self.invalidate_connection_probe();
        let draft = self.connection_form_draft(engine);
        let result = if self.connection_ssh_preset.needs_preset() {
            let Some(tunnel) = self.connection_ssh_preset.inline_draft(String::new()) else {
                self.connection_probe = ProbeState::Finished(Err(
                    datazen_ui_api::ConnectionProbeError::TunnelUnavailable,
                ));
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
        self.connection_probe = ProbeState::submitted(result);
    }

    pub(crate) fn invalidate_connection_probe(&mut self) {
        self.connection_probe_id = self.connection_probe_id.wrapping_add(1);
        self.connection_probe = ProbeState::Idle;
    }

    fn test_redis_connection_form(&mut self) {
        if !self.connection_dialog_open
            || self.kv_draft.probe == ProbeState::Pending
            || self.connection_engine.text.trim() != WORKBENCH_ENGINE
        {
            return;
        }
        let mut draft = self.connection_form_draft(WORKBENCH_ENGINE.into());
        let port = self.connection_port.text.trim();
        if self.connection_edit.is_some() && !port.is_empty() {
            // The dedicated Redis draft probe still accepts a combined endpoint.
            draft.address.push(':');
            draft.address.push_str(port);
        }
        let options = self.kv_draft.options();
        let result = self
            .desktop
            .begin_kv_probe(self.connection_dialog_epoch, &draft, &options)
            .map_err(|_| datazen_ui_api::native_kv::KvProbeError::DraftRejected);
        self.kv_draft.probe = ProbeState::submitted(result);
    }

    pub fn save_connection_form(&mut self) {
        if !self.connection_form_can_submit() {
            return;
        }
        // The linked engine list is a whitelist, not a mode signal.
        let engines = self.desktop.available_engines();
        let demo_fallback = self.demo_fallback_allowed();
        let engine = self.connection_engine.text.trim();
        let engine = match engine {
            "" if demo_fallback && engines.is_empty() => "postgres",
            "" => {
                self.connection_error = Some(if engines.is_empty() {
                    "an engine is required".into()
                } else {
                    format!(
                        "an engine is required — the host links {}",
                        engines.join(", ")
                    )
                });
                return;
            }
            engine => engine,
        }
        .to_owned();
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
        } else if draft.engine == WORKBENCH_ENGINE && engines.iter().any(|e| e == &draft.engine) {
            let options = self.kv_draft.options();
            self.desktop.save_kv_connection(&draft, &options)
        } else {
            let request_id = self.next_connection_mutation_id();
            match self.desktop.start_connection_save(request_id, &draft) {
                ConnectionMutationStart::Complete(result) => result,
                ConnectionMutationStart::Pending => {
                    self.connection_save = ConnectionSaveState::Pending(request_id);
                    return;
                }
            }
        };
        let saved = match result {
            Ok(()) => Ok(true),
            Err(error)
                if demo_fallback
                    && error == DESKTOP_NOT_IMPLEMENTED
                    && self.connection_edit.is_none() =>
            {
                self.workspace.save_connection(&draft).map(|()| false)
            }
            Err(error) => Err(error),
        };
        match saved {
            Ok(saved_on_desktop) => {
                self.finish_connection_save(saved_on_desktop, edited_id.as_deref(), retire_active);
            }
            Err(error) => self.connection_error = Some(error),
        }
    }

    pub(crate) fn complete_connection_save(&mut self, request_id: u64, result: Result<(), String>) {
        if !self.connection_dialog_open
            || self.connection_save != ConnectionSaveState::Pending(request_id)
        {
            if result.is_ok() {
                self.refresh_connections_after_mutation();
            }
            return;
        }
        self.connection_save = ConnectionSaveState::Idle;
        match result {
            Ok(()) => self.finish_connection_save(true, None, false),
            Err(error) => self.connection_error = Some(error),
        }
    }

    pub(crate) fn complete_connection_save_unconfirmed(&mut self, request_id: u64) {
        if self.connection_dialog_open
            && self.connection_save == ConnectionSaveState::Pending(request_id)
        {
            self.connection_save = ConnectionSaveState::Unconfirmed;
            self.connection_password = TextEdit::new("");
            self.connection_error = Some(crate::i18n::with_language(
                self.builtin_language(),
                || crate::i18n::t("newConn.saveUnconfirmed").to_owned(),
            ));
        }
        // A write may already have landed. Refresh actual profiles rather than
        // creating a second token, or deducing identity from a display name.
        self.refresh_connections_after_mutation();
    }

    fn finish_connection_save(
        &mut self,
        saved_on_desktop: bool,
        edited_id: Option<&str>,
        retire_active: bool,
    ) {
        self.close_connection_dialog();
        self.connection_name = TextEdit::new(String::new());
        self.connection_engine = TextEdit::new(String::new());
        self.connection_address = TextEdit::new(String::new());
        self.connection_port = TextEdit::new(String::new());
        self.connection_username = TextEdit::new(String::new());
        self.connection_password = TextEdit::new(String::new());
        self.connection_database = TextEdit::new(String::new());
        if let Some(id) = edited_id {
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

    pub(crate) fn settings_table_export_available(&self) -> bool {
        self.demo_fallback_allowed() || self.desktop.supports_settings_table_export()
    }

    fn settings_export_unavailable(&mut self) {
        self.export_job = None;
        self.export_snapshot = None;
        self.export_error = Some(SETTINGS_EXPORT_UNAVAILABLE.into());
    }

    /// A real export requires an explicit destination and the current table.
    /// The synthetic job is limited to the explicitly selected demo workspace.
    pub fn begin_export_form(&mut self, tx: &mut Tx) {
        if !self.settings_table_export_available() {
            self.settings_export_unavailable();
            return;
        }
        // A real host must have a loaded and selected table. A linked engine
        // list is not evidence of export capability or demo ownership.
        let owner = if self.demo_fallback_allowed() {
            None
        } else {
            let Some(owner) = export_picker_owner(self) else {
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
                && export_picker_owner(state).as_ref() != owner.as_ref()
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
        if !self.settings_table_export_available() {
            self.settings_export_unavailable();
            return;
        }
        let started = self
            .desktop
            .start_export(&table, &format, &range, Some(path));
        let job = match started {
            Ok(job) => Some(job),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED && self.demo_fallback_allowed() => {
                self.workspace.start_export(&format, &range).ok()
            }
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                self.settings_export_unavailable();
                return;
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

    /// Progress belongs to its real host, or to the explicit demo only.
    pub fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot> {
        if !self.settings_table_export_available() {
            return None;
        }
        if let Some(snapshot) = self.desktop.host_job_progress(job) {
            return Some(snapshot);
        }
        if self.demo_fallback_allowed() {
            self.workspace.job_progress(job)
        } else {
            None
        }
    }

    /// Pull one progress snapshot. No streaming, no polling.
    pub fn refresh_export_progress(&mut self) {
        if let Some(job) = self.export_job {
            self.export_snapshot = self.job_progress(job);
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod mutation_tests;
