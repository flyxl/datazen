//! Connection share/import dialog — port of
//! `packages/frontend/src/components/connection/ConnectionShareDialog.tsx`.
//!
//! Export paints two password fields with the exact React required/mismatch
//! keys, builds a UTC-dated `.datazenconnection` filename and stages one host
//! request; success closes and reports the count, failure maps through
//! [`ipc_connection_share_error`] with `common.exportFailed` fallback. Import
//! derives title/action/width from `mode` + `importSource` and paints the shared
//! import-fields view. All async work is injected: a press emits [`ShareAction`],
//! the host stages it and later delivers [`ShareEvent`] with an `epoch` (a late
//! answer for an old epoch is ignored). No fake IPC.
//!
//! ## Local stand-ins (removal stages)
//! - **T346 `useConnectionImport`** → [`ImportFlowState`] and
//!   [`ShareState::begin_import`] / [`ShareState::apply`]; remove when the hook
//!   port lands and drive it from the host.
//!
//! ## Keys
//! `connection-share-dialog` (+ Dialog's `-title`/`-body`/`-footer`/`-close`),
//! `connection-share-password`, `connection-share-confirm-password`,
//! `connection-share-password-error`, `connection-share-cancel`,
//! `connection-share-primary`, plus shared import testids
//! `connection-import-fields`, `import-data-path`, `import-browse-folder`,
//! `import-browse-file`, `import-selected-file`, `import-password-input`,
//! `connection-import-error`.
use super::connection_import_fields::{self, ConnectionImportFields, ImportAction, ImportVm};
use crate::i18n::t;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::kit::kit;
use chrono::{Datelike, Utc};
use datazen_ui_api::{import_file_password_policy, ImportPasswordPolicy, ShareErrorSource};
use rune::{col, text, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};
use std::rc::Rc;
const ROOT_KEY: &str = "connection-share-dialog";
/// React `max-w-sm` / `max-w-md` / `max-w-lg` in points (1rem = 16pt).
#[allow(dead_code)] // layout token; consumed by build and the geometry tests
pub const WIDTH_EXPORT: f32 = 384.0;
#[allow(dead_code)] // layout token; consumed by build and the geometry tests
pub const WIDTH_IMPORT_FILE: f32 = 448.0;
#[allow(dead_code)] // layout token; consumed by build and the geometry tests
pub const WIDTH_IMPORT_APP: f32 = 512.0;
/// React `ConnectionShareMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(dead_code)] // VM surface; wired by the view/outstanding host track
pub enum ShareMode {
    #[default]
    Export,
    Import,
}
/// React `ConnectionImportSource = 'file' | ConnectionImportApp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(dead_code)] // VM surface; wired by the view/outstanding host track
pub enum ImportSource {
    #[default]
    File,
    Dbx,
    Navicat,
    DataGrip,
    Dbeaver,
    TablePlus,
}

#[allow(dead_code)] // VM surface; consumed by title/label resolution and tests
impl ImportSource {
    /// React `isImportApp`: every source except `'file'`.
    pub fn is_app(self) -> bool {
        !matches!(self, Self::File)
    }

    /// React `CONNECTION_IMPORT_APP_LABEL` — brand names, not i18n keys.
    pub fn app_label(self) -> Option<&'static str> {
        match self {
            Self::Dbx => Some("DBX"),
            Self::Navicat => Some("Navicat"),
            Self::DataGrip => Some("DataGrip"),
            Self::Dbeaver => Some("DBeaver"),
            Self::TablePlus => Some("TablePlus"),
            Self::File => None,
        }
    }
}

/// Which React `browsePath('folder' | 'file')` button was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; delivered from the import-fields stand-in
pub enum BrowseKind {
    Folder,
    File,
}

/// React `ConnectionImportResult` (the fields the dialog forwards).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; delivered by ShareEvent::Imported
pub struct ImportResult {
    pub imported: u64,
    pub overwritten: u64,
    pub groups_added: u64,
    pub skipped: Vec<String>,
    pub source_format: Option<String>,
}

/// React `new Date().toISOString().slice(0, 10).replace(/-/g, '')`.
#[allow(dead_code)] // pure helper; consumed by begin_export and the tests
pub fn utc_date_ymd() -> String {
    let now = Utc::now();
    format!("{:04}{:02}{:02}", now.year(), now.month(), now.day())
}

/// React `datazen-connections-${date}.datazenconnection`.
#[allow(dead_code)] // pure helper; consumed by begin_export and the tests
pub fn export_filename(date_ymd: &str) -> String {
    format!("datazen-connections-{date_ymd}.datazenconnection")
}

pub(crate) fn share_palette(dark: bool) -> Kit {
    let mut palette = kit(dark).clone();
    palette.c.bg_base = palette.c.surface_weak;
    palette.c.bg_icon_button_contrast = palette.c.bg_accent;
    palette.c.submit_highlight = rune::Color::TRANSPARENT;
    palette
}

fn translate_share_text(key: &str, params: &[(&str, String)]) -> String {
    let mut message = t(key).to_owned();
    for (name, value) in params {
        message = message.replace(&format!("{{{name}}}"), value);
    }
    message
}

pub fn translate_connection_share_error(message: &str, fallback: &str) -> String {
    datazen_ui_api::translate_connection_share_error(message, &translate_share_text, fallback)
}

pub fn ipc_connection_share_error(raw: &str, fallback: &str) -> String {
    datazen_ui_api::ipc_connection_share_error(
        ShareErrorSource::String(raw),
        &translate_share_text,
        fallback,
    )
}

fn push_error(slot: &mut String, raw: &str, fallback: &str, out: &mut Vec<ShareOutput>) {
    let mapped = ipc_connection_share_error(raw, fallback);
    *slot = mapped.clone();
    out.push(ShareOutput::Error(mapped));
}

/// Whether the selected connection file format requires a password.
pub fn import_password_required(path: &str) -> bool {
    import_file_password_policy(path) == ImportPasswordPolicy::Required
}

// ---- state machine ---------------------------------------------------------

/// React `useConnectionImport`'s values (T346 stand-in, removal stage above).
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // VM surface; owned by the host until T346 lands
pub struct ImportFlowState {
    pub password: TextEdit,
    pub data_path: TextEdit,
    pub path_found: bool,
    pub detecting: bool,
    pub submitting: bool,
    pub selected_file: Option<String>,
    pub local_error: String,
}

impl ImportFlowState {
    /// React `busy = submitting || detecting`.
    pub fn busy(&self) -> bool {
        self.submitting || self.detecting
    }
}

/// A validated export request handed to the host. `epoch` ties the late answer
/// to this submission.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; wired by the host/outstanding view track
pub struct ExportRequest {
    pub password: String,
    pub filename: String,
    pub epoch: u64,
}

/// All React `useState` values of the dialog plus import state and epoch.
#[derive(Clone, Debug)]
#[allow(dead_code)] // VM surface; owned by the host until the view track wires it
pub struct ShareState {
    pub open: bool,
    pub(crate) open_epoch: u64,
    pub mode: ShareMode,
    pub source: ImportSource,
    pub password: TextEdit,
    pub confirm_password: TextEdit,
    pub submitting: bool,
    pub local_error: String,
    pub epoch: u64,
    pub import: ImportFlowState,
}

#[allow(dead_code)] // initial-state convenience; wired by the host/view track
impl ShareState {
    pub fn new(mode: ShareMode, source: ImportSource) -> Self {
        Self {
            open: false,
            open_epoch: 0,
            mode,
            source,
            password: TextEdit::new(String::new()),
            confirm_password: TextEdit::new(String::new()),
            submitting: false,
            local_error: String::new(),
            epoch: 0,
            import: ImportFlowState::default(),
        }
    }

    /// React `handleExportSubmit` prologue + validation. On a guard failure the
    /// exact localised key text is stored and `None` returned (no IPC staged).
    pub fn begin_export(&mut self, date_ymd: &str) -> Option<ExportRequest> {
        self.local_error.clear();
        let password = self.password.text.clone();
        if password.trim().is_empty() {
            self.local_error = t("connShare.passwordRequired").to_owned();
            return None;
        }
        if password != self.confirm_password.text {
            self.local_error = t("connShare.passwordMismatch").to_owned();
            return None;
        }
        self.submitting = true;
        self.epoch = self.epoch.wrapping_add(1);
        Some(ExportRequest {
            password,
            filename: export_filename(date_ymd),
            epoch: self.epoch,
        })
    }

    /// The first press of the file flow only picks a file; the second imports.
    pub fn begin_import(&mut self) -> Option<ShareAction> {
        self.import.local_error.clear();
        if self.source.is_app() {
            if self.import.data_path.text.trim().is_empty() && !self.import.path_found {
                self.import.local_error = t("connShare.pathRequired").to_owned();
                return None;
            }
            self.import.submitting = true;
            self.epoch = self.epoch.wrapping_add(1);
            return Some(ShareAction::ImportFromApp {
                epoch: self.epoch,
                password: self.import.password.text.clone(),
                path: self.import.data_path.text.clone(),
                source: self.source,
            });
        }

        if let Some(file) = self.import.selected_file.clone() {
            if import_password_required(&file) && self.import.password.text.trim().is_empty() {
                self.import.local_error = t("connShare.encryptedImportPasswordRequired").to_owned();
                return None;
            }
            self.import.submitting = true;
            self.epoch = self.epoch.wrapping_add(1);
            Some(ShareAction::ImportAtPath {
                epoch: self.epoch,
                password: self.import.password.text.clone(),
                path: file,
            })
        } else {
            self.import.submitting = true;
            self.epoch = self.epoch.wrapping_add(1);
            Some(ShareAction::PickImportFile { epoch: self.epoch })
        }
    }

    /// Apply a host answer (stale epochs ignored); returns the callback outputs.
    pub fn apply(&mut self, event: ShareEvent, fallback: &str) -> Vec<ShareOutput> {
        if event.epoch() != self.epoch {
            return Vec::new();
        }
        let mut out = Vec::new();
        match event {
            ShareEvent::Exported { result, .. } => {
                self.submitting = false;
                match result {
                    Ok(count) => {
                        out.extend([ShareOutput::Close, ShareOutput::ExportSuccess(count)])
                    }
                    // React's catch calls onError only; localError stays for guards.
                    Err(m) => {
                        out.push(ShareOutput::Error(ipc_connection_share_error(&m, fallback)))
                    }
                }
            }
            ShareEvent::FilePicked { result, .. } => {
                self.import.submitting = false;
                match result {
                    Ok(Some(path)) => self.import.selected_file = Some(path),
                    Ok(None) => {}
                    Err(m) => push_error(&mut self.import.local_error, &m, fallback, &mut out),
                }
            }
            ShareEvent::PathDetected { path, found, .. } => {
                self.import.detecting = false;
                self.import.data_path = TextEdit::new(path);
                self.import.path_found = found;
            }
            ShareEvent::PathPicked { result, .. } => {
                self.import.detecting = false;
                match result {
                    Ok(path) => {
                        self.import.data_path = TextEdit::new(path);
                        self.import.path_found = true;
                    }
                    Err(m) => push_error(&mut self.import.local_error, &m, fallback, &mut out),
                }
            }
            ShareEvent::Imported { result, .. } => {
                self.import.submitting = false;
                match result {
                    Ok(value) => {
                        out.extend([ShareOutput::Close, ShareOutput::ImportSuccess(value)])
                    }
                    Err(m) => push_error(&mut self.import.local_error, &m, fallback, &mut out),
                }
            }
        }
        out
    }

    /// React `primaryActionLabel`.
    pub fn primary_label(&self) -> String {
        if self.mode == ShareMode::Export {
            return t("connShare.exportAction").to_owned();
        }
        if !self.source.is_app() && self.import.selected_file.is_none() {
            t("connShare.chooseImportFile").to_owned()
        } else {
            t("connShare.importAction").to_owned()
        }
    }

    /// React `title`, including the `{app}` substitution for app imports.
    pub fn title(&self) -> String {
        if self.mode == ShareMode::Export {
            return t("common.exportConnections").to_owned();
        }
        match self.source.app_label() {
            Some(label) => t("connShare.importFromAppTitle").replace("{app}", label),
            None => t("common.importConnections").to_owned(),
        }
    }

    /// React `dialogWidthClass` mapped to points.
    pub fn width(&self) -> f32 {
        if self.mode == ShareMode::Export {
            WIDTH_EXPORT
        } else if self.source.is_app() {
            WIDTH_IMPORT_APP
        } else {
            WIDTH_IMPORT_FILE
        }
    }

    /// React's cancel / primary `disabled` expressions.
    pub fn footer_disabled(&self) -> (bool, bool) {
        if self.mode == ShareMode::Export {
            (self.submitting, self.submitting)
        } else {
            (
                self.submitting || self.import.submitting,
                self.submitting || self.import.busy(),
            )
        }
    }
}

/// Presses the component asks its owner to perform. No IPC is executed here.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; handled by the host/outstanding view track
pub enum ShareAction {
    Close,
    /// Host calls `ShareState::begin_export(&date)` and stages the request.
    ExportSubmit {
        date: String,
    },
    ImportSubmit,
    ChangeImportFile,
    ImportFromApp {
        epoch: u64,
        password: String,
        path: String,
        source: ImportSource,
    },
    ImportAtPath {
        epoch: u64,
        password: String,
        path: String,
    },
    PickImportFile {
        epoch: u64,
    },
    BrowsePath {
        source: ImportSource,
        kind: BrowseKind,
    },
}

/// Host answers delivered back to [`ShareState::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; delivered by the host/outstanding view track
pub enum ShareEvent {
    Exported {
        epoch: u64,
        result: Result<u64, String>,
    },
    FilePicked {
        epoch: u64,
        result: Result<Option<String>, String>,
    },
    PathDetected {
        epoch: u64,
        path: String,
        found: bool,
    },
    PathPicked {
        epoch: u64,
        result: Result<String, String>,
    },
    Imported {
        epoch: u64,
        result: Result<ImportResult, String>,
    },
}

#[allow(dead_code)] // VM surface; consumed by apply's epoch guard
impl ShareEvent {
    pub fn epoch(&self) -> u64 {
        match self {
            Self::Exported { epoch, .. }
            | Self::FilePicked { epoch, .. }
            | Self::PathDetected { epoch, .. }
            | Self::PathPicked { epoch, .. }
            | Self::Imported { epoch, .. } => *epoch,
        }
    }
}

/// Side effects the host forwards to the component's callbacks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // VM surface; handled by the host/outstanding view track
pub enum ShareOutput {
    Close,
    ExportSuccess(u64),
    ImportSuccess(ImportResult),
    Error(String),
}

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, ShareAction, &mut rune::Tx) + 'static>;

/// Builder for the ported dialog. `S` owns the [`ShareState`] and the text edits
/// the fields bind to; the widget never owns a file or an IPC call.
#[allow(dead_code)] // reusable component; mounted by the outstanding view track
pub struct ConnectionShareDialog<'a, S: 'static> {
    state: &'a ShareState,
    date: Option<String>,
    password_edit: EditFn<S>,
    confirm_edit: EditFn<S>,
    import_password_edit: EditFn<S>,
    import_path_edit: EditFn<S>,
    on_action: Option<ActionFn<S>>,
}

#[allow(dead_code)] // reusable component; mounted by the outstanding view track
impl<'a, S: 'static> ConnectionShareDialog<'a, S> {
    /// The four text edits are required: a rune text field only takes focus
    /// when it can reach the `TextEdit` it edits, so a missing accessor would
    /// make the field a dead control.
    pub fn new(
        state: &'a ShareState,
        password_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        confirm_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        import_password_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        import_path_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            date: None,
            password_edit: Rc::new(password_edit),
            confirm_edit: Rc::new(confirm_edit),
            import_password_edit: Rc::new(import_password_edit),
            import_path_edit: Rc::new(import_path_edit),
            on_action: None,
        }
    }

    /// Override the UTC date used in the export filename (tests pin this).
    pub fn date(mut self, date: impl Into<String>) -> Self {
        self.date = Some(date.into());
        self
    }

    pub fn on_action(self, f: impl Fn(&mut S, ShareAction) + 'static) -> Self {
        self.on_action_tx(move |state, action, _| f(state, action))
    }

    pub(crate) fn on_action_tx(
        mut self,
        f: impl Fn(&mut S, ShareAction, &mut rune::Tx) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let k = share_palette(dark);
        let state = self.state;
        let date = self.date.clone().unwrap_or_else(utc_date_ymd);
        let (cancel_disabled, primary_disabled) = state.footer_disabled();
        let exporting = state.mode == ShareMode::Export;
        let mut dialog = Dialog::new(ROOT_KEY, state.title())
            .open(state.open)
            .open_epoch(state.open_epoch)
            .width(state.width())
            .fit()
            .header_pad((21.0, if exporting { 17.5 } else { 17.0 }))
            .body_pad((21.0, 16.0))
            .footer_pad((21.0, 12.0))
            .footer_height(62.0)
            .body_max_height(360.0);
        if exporting {
            dialog = dialog.description(t("connShare.exportHint"));
        }
        dialog = dialog.child(if exporting {
            build_export_body(kit(dark), state, &self)
        } else {
            build_import_fields(state, &self, dark)
        });
        let footer = |key: &str, label: String, variant, disabled, action: ShareAction| {
            let button = Button::new(label)
                .variant(variant)
                .control_size(ControlSize::ExtraLarge)
                .disabled(disabled);
            let Some(callback) = self.on_action.clone().filter(|_| !disabled) else {
                return button.build(&k).key(key);
            };
            let activate = move |s: &mut S, tx: &mut Tx| callback(s, action.clone(), tx);
            focused_enter(
                button.on_press_tx(activate.clone()).build(&k).key(key),
                key.to_owned(),
                activate,
            )
        };
        dialog = dialog.footer(footer(
            "connection-share-dialog-cancel",
            t("common.cancel").into(),
            ButtonVariant::Outline,
            cancel_disabled,
            ShareAction::Close,
        ));
        dialog = dialog.footer(footer(
            "connection-share-dialog-primary",
            state.primary_label(),
            ButtonVariant::Submit,
            primary_disabled,
            if exporting {
                ShareAction::ExportSubmit { date }
            } else {
                ShareAction::ImportSubmit
            },
        ));
        if let Some(on_action) = self.on_action.clone() {
            dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, tx| {
                on_action(s, ShareAction::Close, tx)
            });
        }
        dialog.build(&k, layer);
    }
}

/// A password field built on kit `TextInput` so `disabled(true)` genuinely
/// removes the edit accessor (a pasted keystroke cannot reach `state`).
fn secure_field<S: 'static>(
    k: &Kit,
    key: String,
    edit: &TextEdit,
    label: &str,
    disabled: bool,
    accessor: Option<EditFn<S>>,
) -> El {
    let mut input = rune_kit::TextInput::new(edit)
        .height(40.0)
        .secure()
        .label(t(label))
        .disabled(disabled);
    if !disabled {
        if let Some(accessor) = accessor {
            input = input.on_edit(move |s: &mut S| accessor(s));
        }
    }
    input.build(k).key(key).w_full().min_w(0.0)
}

/// Export body: password, confirm, local-error banner (React's three children).
fn build_export_body<S: 'static>(
    k: &Kit,
    state: &ShareState,
    owner: &ConnectionShareDialog<'_, S>,
) -> El {
    let disabled = state.submitting;
    let password = secure_field(
        k,
        format!("{ROOT_KEY}-password"),
        &state.password,
        "connShare.password",
        disabled,
        Some(owner.password_edit.clone()),
    );
    let confirm = secure_field(
        k,
        format!("{ROOT_KEY}-confirm-password"),
        &state.confirm_password,
        "connShare.confirmPassword",
        disabled,
        Some(owner.confirm_edit.clone()),
    );

    let mut body = col()
        .key(format!("{ROOT_KEY}-export-fields"))
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(field_label(
                    k,
                    "connShare.password",
                    format!("{ROOT_KEY}-password-label"),
                ))
                .child(password),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(field_label(
                    k,
                    "connShare.confirmPassword",
                    format!("{ROOT_KEY}-confirm-password-label"),
                ))
                .child(confirm),
        );
    if !state.local_error.is_empty() {
        body = body.child(
            text(state.local_error.clone())
                .key(format!("{ROOT_KEY}-password-error"))
                .font(k.ty.text_xsmall)
                .color(k.c.danger.fg)
                .radius(6.0)
                .px(12.0)
                .py(8.0)
                .fill(k.alpha(k.c.danger.fg, 0.1))
                .wrap_anywhere(),
        );
    }
    body
}

fn field_label(k: &Kit, key: &str, el_key: impl Into<String>) -> El {
    text(t(key))
        .key(el_key)
        .font(TextStyle::new(12.0, 500.0).lh(16.0))
        .color(k.c.text_muted)
}

fn build_import_fields<S: 'static>(
    state: &ShareState,
    owner: &ConnectionShareDialog<'_, S>,
    dark: bool,
) -> El {
    let flow = &state.import;
    let mut fields = ConnectionImportFields::<S>::new(ImportVm {
        password: flow.password.clone(),
        data_path: flow.data_path.clone(),
        path_found: flow.path_found,
        app_import: state.source.is_app(),
        busy: flow.busy(),
        submitting: flow.submitting,
        local_error: flow.local_error.clone(),
        selected_file: flow.selected_file.clone(),
        password_required: flow
            .selected_file
            .as_deref()
            .is_some_and(import_password_required),
        inline: false,
    })
    .on_fields(
        owner.import_path_edit.clone(),
        owner.import_password_edit.clone(),
    );
    if let Some(on_action) = owner.on_action.clone() {
        let source = state.source;
        fields = fields.on_action_tx(move |s, action, tx| {
            let action = match action {
                ImportAction::PickImportFile => ShareAction::ChangeImportFile,
                ImportAction::BrowsePath(kind) => ShareAction::BrowsePath {
                    source,
                    kind: match kind {
                        connection_import_fields::BrowseKind::File => BrowseKind::File,
                        connection_import_fields::BrowseKind::Folder => BrowseKind::Folder,
                    },
                },
            };
            on_action(s, action, tx);
        });
    }
    fields.build(dark)
}
