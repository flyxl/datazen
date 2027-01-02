
use std::rc::Rc;

use rune::{El, Tx};

use crate::ui::confirm_dialog::{ConfirmDialog, ConfirmKind};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfirmOptionsVm {
    pub title: String,
    pub message: String,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub kind: ConfirmKind,
    pub badge: Option<String>,
    pub code_preview: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ConfirmDialogState {
    pub pending_id: u64,
    pub pending: Option<ConfirmOptionsVm>,
    pub copied: bool,
}

impl ConfirmDialogState {
    pub fn open(&mut self, options: ConfirmOptionsVm) -> u64 {
        self.pending_id = self.pending_id.saturating_add(1).max(1);
        self.pending = Some(options);
        self.copied = false;
        self.pending_id
    }

    pub fn answer(&mut self, id: u64, result: bool) -> Option<bool> {
        if self.pending.is_none() || id != self.pending_id {
            return None;
        }
        self.pending = None;
        Some(result)
    }

    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    pub fn answer_pending(&mut self, result: bool) -> Option<bool> {
        self.answer(self.pending_id, result)
    }
}

type ResolvedFn<S> = Rc<dyn Fn(&mut S, bool, &mut Tx) + 'static>;

pub struct ConfirmDialogHost<'a, S: 'static> {
    state: &'a ConfirmDialogState,
    on_resolved: Option<ResolvedFn<S>>,
    settings_warning_style: bool,
}

impl<'a, S: 'static> ConfirmDialogHost<'a, S> {
    pub fn new(state: &'a ConfirmDialogState) -> Self {
        Self {
            state,
            on_resolved: None,
            settings_warning_style: false,
        }
    }

    pub(crate) fn settings_warning_style(mut self) -> Self {
        self.settings_warning_style = true;
        self
    }

    crate::ui::tx_callbacks! {
        on_resolved(result: bool)
        pub on_resolved_tx;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let Some(options) = &self.state.pending else {
            return;
        };

        let on_resolved = self.on_resolved.clone();
        let forward = move |s: &mut S, result: bool, tx: &mut Tx| {
            if let Some(on_resolved) = &on_resolved {
                on_resolved(s, result, tx);
            }
        };

        let mut dialog =
            ConfirmDialog::<S>::new("confirm-dialog", &options.title, &options.message)
                .kind(options.kind)
                .copied(self.state.copied);
        if self.settings_warning_style {
            dialog = dialog.desktop_warning_style();
        }
        if let Some(badge) = &options.badge {
            dialog = dialog.badge(badge);
        }
        if let Some(preview) = &options.code_preview {
            dialog = dialog.code_preview(preview);
        }
        if let Some(description) = &options.description {
            dialog = dialog.description(description);
        }
        if let Some(label) = &options.confirm_label {
            dialog = dialog.confirm_label(label);
        }
        if let Some(label) = &options.cancel_label {
            dialog = dialog.cancel_label(label);
        }
        let confirm_forward = forward.clone();
        dialog = dialog.on_confirm_tx(move |s: &mut S, tx| confirm_forward(s, true, tx));
        let cancel_forward = forward;
        dialog = dialog.on_cancel_tx(move |s: &mut S, tx| cancel_forward(s, false, tx));
        dialog.build(dark, layer);
    }
}
