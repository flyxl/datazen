
use std::rc::Rc;

use rune::{El, Tx};

use crate::components::connection::connection_share_dialog::{
    ConnectionShareDialog, ImportResult, ImportSource, ShareAction, ShareEvent, ShareMode,
    ShareOutput, ShareState,
};
use crate::i18n::t;
use crate::ui::result_message::ResultMessageDialog;
pub use crate::ui::result_message::{MessageDialogState, MessageKind};

pub trait ShareHostPort {
    fn refresh_connections(&mut self);
}

fn fill(key: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = t(key).to_owned();
    for (name, value) in pairs {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

pub fn format_import_success(result: &ImportResult) -> String {
    let imported = result.imported.to_string();
    let overwritten = result.overwritten.to_string();
    let groups_added = result.groups_added.to_string();
    if !result.skipped.is_empty() {
        let skipped = result.skipped.len().to_string();
        fill(
            "connShare.importSuccessWithSkipped",
            &[
                ("imported", &imported),
                ("overwritten", &overwritten),
                ("groupsAdded", &groups_added),
                ("skipped", &skipped),
            ],
        )
    } else {
        fill(
            "connShare.importSuccess",
            &[
                ("imported", &imported),
                ("overwritten", &overwritten),
                ("groupsAdded", &groups_added),
            ],
        )
    }
}

pub fn format_export_success(count: u64) -> String {
    let count = count.to_string();
    fill("connShare.exportSuccess", &[("count", &count)])
}

#[derive(Clone, Debug)]
pub struct ConnectionShareDialogHost {
    pub share: ShareState,
    pub message: MessageDialogState,
}

impl Default for ConnectionShareDialogHost {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectionShareDialogHost {
    pub fn new() -> Self {
        Self {
            share: ShareState::new(ShareMode::Export, ImportSource::File),
            message: MessageDialogState::default(),
        }
    }

    pub fn open(&mut self, mode: ShareMode, source: ImportSource) {
        let open_epoch = self.share.open_epoch.wrapping_add(1);
        self.share = ShareState::new(mode, source);
        self.share.open_epoch = open_epoch;
        self.share.open = true;
    }

    pub fn close(&mut self) {
        self.share.open = false;
    }

    pub fn show_message(&mut self, text: impl Into<String>, kind: MessageKind) {
        self.message.text = text.into();
        self.message.kind = kind;
        self.message.open = true;
    }

    pub fn close_message(&mut self) {
        self.message.open = false;
    }

    pub fn handle_action(&mut self, action: ShareAction) {
        if action == ShareAction::Close {
            self.close();
        }
    }

    pub fn handle_outputs(&mut self, outputs: Vec<ShareOutput>, port: &mut dyn ShareHostPort) {
        for output in outputs {
            match output {
                ShareOutput::Close => self.close(),
                ShareOutput::ExportSuccess(count) => {
                    self.show_message(format_export_success(count), MessageKind::Success);
                }
                ShareOutput::ImportSuccess(result) => {
                    self.show_message(format_import_success(&result), MessageKind::Success);
                    port.refresh_connections();
                }
                ShareOutput::Error(message) => {
                    self.close();
                    self.show_message(message, MessageKind::Error);
                }
            }
        }
    }

    pub fn apply_event(&mut self, event: ShareEvent, fallback: &str, port: &mut dyn ShareHostPort) {
        let outputs = self.share.apply(event, fallback);
        self.handle_outputs(outputs, port);
    }
}

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, ShareAction, &mut Tx) + 'static>;
type TxFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

pub struct HostView<'a, S: 'static> {
    host: &'a ConnectionShareDialogHost,
    password: EditFn<S>,
    confirm: EditFn<S>,
    import_password: EditFn<S>,
    import_path: EditFn<S>,
    copied: bool,
    on_action: Option<ActionFn<S>>,
    on_message_close: Option<TxFn<S>>,
    on_copy: Option<TxFn<S>>,
}

impl<'a, S: 'static> HostView<'a, S> {
    pub fn new(
        host: &'a ConnectionShareDialogHost,
        password: impl for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static,
        confirm: impl for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static,
        import_password: impl for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static,
        import_path: impl for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit + 'static,
    ) -> Self {
        Self {
            host,
            password: Rc::new(password),
            confirm: Rc::new(confirm),
            import_password: Rc::new(import_password),
            import_path: Rc::new(import_path),
            copied: false,
            on_action: None,
            on_message_close: None,
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub copied: bool;
    }

    crate::ui::tx_callbacks! {
        on_action(value: ShareAction)
        pub(crate) on_action_tx;

        on_message_close()
        pub(crate) on_message_close_tx;
    }

    crate::ui::callbacks! {
        on_copy(&mut S, &mut Tx);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let host = self.host;
        let mut share_dialog = ConnectionShareDialog::<S>::new(
            &host.share,
            move |s: &mut S| (&*self.password)(s),
            move |s: &mut S| (&*self.confirm)(s),
            move |s: &mut S| (&*self.import_password)(s),
            move |s: &mut S| (&*self.import_path)(s),
        );
        if let Some(on_action) = self.on_action.clone() {
            share_dialog =
                share_dialog.on_action_tx(move |s: &mut S, action, tx| on_action(s, action, tx));
        }
        share_dialog.build(dark, layer);

        if let Some(close) = self.on_message_close {
            ResultMessageDialog::<S> {
                message: &host.message,
                epoch: host.share.epoch,
                copied: self.copied,
                on_close: close,
                on_copy: self
                    .on_copy
                    .map(|copy| Rc::new(move |s: &mut S, tx: &mut Tx, _: &str| copy(s, tx)) as _),
            }
            .mount(dark, layer);
        }
    }
}
