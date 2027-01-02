use super::connection_import_fields::{self, ConnectionImportFields, ImportAction, ImportVm};
use crate::ui::dialog::Dialog;
use crate::ui::prelude::*;
use chrono::{Datelike, Utc};
use datazen_ui_api::{import_file_password_policy, ImportPasswordPolicy, ShareErrorSource};
use rune::TextEdit;
use std::rc::Rc;
const ROOT_KEY: &str = "connection-share-dialog";
pub const WIDTH_EXPORT: f32 = 384.0;
pub const WIDTH_IMPORT_FILE: f32 = 448.0;
pub const WIDTH_IMPORT_APP: f32 = 512.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShareMode {
    #[default]
    Export,
    Import,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ImportSource {
    #[default]
    File,
    Dbx,
    Navicat,
    DataGrip,
    Dbeaver,
    TablePlus,
}

impl ImportSource {
    pub fn is_app(self) -> bool {
        !matches!(self, Self::File)
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowseKind {
    Folder,
    File,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportResult {
    pub imported: u64,
    pub overwritten: u64,
    pub groups_added: u64,
    pub skipped: Vec<String>,
    pub source_format: Option<String>,
}

pub fn utc_date_ymd() -> String {
    let now = Utc::now();
    format!("{:04}{:02}{:02}", now.year(), now.month(), now.day())
}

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

pub fn import_password_required(path: &str) -> bool {
    import_file_password_policy(path) == ImportPasswordPolicy::Required
}


#[derive(Clone, Debug, Default)]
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
    pub fn busy(&self) -> bool {
        self.submitting || self.detecting
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    pub password: String,
    pub filename: String,
    pub epoch: u64,
}

#[derive(Clone, Debug)]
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

    pub fn title(&self) -> String {
        if self.mode == ShareMode::Export {
            return t("common.exportConnections").to_owned();
        }
        match self.source.app_label() {
            Some(label) => t("connShare.importFromAppTitle").replace("{app}", label),
            None => t("common.importConnections").to_owned(),
        }
    }

    pub fn width(&self) -> f32 {
        if self.mode == ShareMode::Export {
            WIDTH_EXPORT
        } else if self.source.is_app() {
            WIDTH_IMPORT_APP
        } else {
            WIDTH_IMPORT_FILE
        }
    }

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareAction {
    Close,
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

#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareOutput {
    Close,
    ExportSuccess(u64),
    ImportSuccess(ImportResult),
    Error(String),
}

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, ShareAction, &mut rune::Tx) + 'static>;

pub struct ConnectionShareDialog<'a, S: 'static> {
    state: &'a ShareState,
    date: Option<String>,
    password_edit: EditFn<S>,
    confirm_edit: EditFn<S>,
    import_password_edit: EditFn<S>,
    import_path_edit: EditFn<S>,
    on_action: Option<ActionFn<S>>,
}

impl<'a, S: 'static> ConnectionShareDialog<'a, S> {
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

    crate::ui::setters! {
        pub date: impl Into<String> => Into::into => Some;
    }

    crate::ui::tx_callbacks! {
        on_action(value: ShareAction)
        pub(crate) on_action_tx;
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
            let button = button::extra_large(label, variant).disabled(disabled);
            let Some(callback) = self.on_action.clone().filter(|_| !disabled) else {
                return button.build_keyed(&k, key);
            };
            let activate = move |s: &mut S, tx: &mut Tx| callback(s, action.clone(), tx);
            button::activated(button, &k, key, activate)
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

fn secure_field<S: 'static>(
    k: &Kit,
    key: String,
    edit: &TextEdit,
    label: &str,
    disabled: bool,
    accessor: Option<EditFn<S>>,
) -> El {
    let mut input = crate::ui::field::TextField::standard(key, edit)
        .text_style(k.ty.ui_compact)
        .height(40.0)
        .secure()
        .label(t(label))
        .disabled(disabled);
    if !disabled {
        if let Some(accessor) = accessor {
            input = input.on_edit(move |s: &mut S| accessor(s));
        }
    }
    input.build(k.dark).fit_width()
}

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

    let mut body = crate::ui::layout::flexible_stack(format!("{ROOT_KEY}-export-fields"), 12.0)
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
            crate::ui::typography::error_caption(k, state.local_error.clone())
                .key(format!("{ROOT_KEY}-password-error"))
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
    k.muted_text(t(key), crate::ui::typography::SMALL_MEDIUM)
        .key(el_key.into())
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
