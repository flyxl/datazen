//! ConfirmDialog base — port of `packages/ui/src/ConfirmDialog.tsx`.
//!
//! A `ui/dialog.rs` modal with a message (optionally badged and described),
//! a warning glyph for `kind: 'warning'`, an optional truncated SQL preview
//! with a copy affordance, and ghost/danger confirm-cancel footer buttons.
//! This is the base the `hooks/useConfirmDialog` port renders; the React
//! side reaches it through the `components/ui/ConfirmDialog.tsx` re-export
//! shell, which the migration classifies as `X` (vanishes).
//!
//! ## What maps where
//!
//! - `useCopyFeedback(2000)` is the host's copied-flag projection
//!   ([`ConfirmDialog::copied`]), the same seam `ui/copyable.rs`'s
//!   `CopyButton` uses (whose feedback the T029 fix round pinned at
//!   1500ms — this one is deliberately longer, as its React comment says:
//!   more time to notice what was copied inside a destructive confirm).
//! - `truncateCodePreview` (12 lines / 2000 chars) is pure and pinned
//!   byte-for-byte by the tests.
//! - `kind === 'warning'`'s `text-amber-500` glyph and the badge's amber
//!   tint map to the kit's `warning` role tokens (`c.warning.fg` /
//!   `c.warning.bg`); `variant={kind === 'warning' ? 'danger' : 'primary'}`
//!   maps to the kit `Danger` / `Submit` button variants.
//! - The preview `<pre>` renders as a mono text block; inside a dialog body
//!   the body's own scroll carries overflow when the window is short
//!   (React `max-h-40 overflow-auto` localises it — a documented delta).
//!
//! Keys: `confirm-dialog-cancel` / `confirm-dialog-ok` /
//! `confirm-dialog-copy-sql` (React data-testids, verbatim) plus the
//! `ui/dialog.rs` shell keys from the passed key prefix. The truncation
//! note and the copy label read the same i18n keys React does.

use std::rc::Rc;

use rune::{col, icon, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::icons::ICON_ALERT_TRIANGLE;
use crate::ui::copyable::CopyButton;
use crate::ui::dialog::{focused_enter, Dialog};

/// React `kind?: 'warning' | 'info'` (default `warning`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
pub enum ConfirmKind {
    #[default]
    Warning,
    Info,
}

/// React `CODE_PREVIEW_MAX_LINES`.
#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
pub const CODE_PREVIEW_MAX_LINES: usize = 12;
/// React `CODE_PREVIEW_MAX_CHARS`.
#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
pub const CODE_PREVIEW_MAX_CHARS: usize = 2000;

/// React `truncateCodePreview`: within both limits verbatim; otherwise the
/// first 12 lines and the truncated flag (the caller appends the ellipsis).
#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
pub fn truncate_code_preview(raw: &str) -> (String, bool) {
    let lines = raw.split('\n').count();
    if lines <= CODE_PREVIEW_MAX_LINES && raw.len() <= CODE_PREVIEW_MAX_CHARS {
        return (raw.to_owned(), false);
    }
    let truncated = raw
        .split('\n')
        .take(CODE_PREVIEW_MAX_LINES)
        .collect::<Vec<&str>>()
        .join("\n");
    (truncated, true)
}

type ConfirmFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

/// The confirm dialog builder, generic over the owning state `S` (the
/// `ui/dialog.rs` composition pattern).
#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
pub struct ConfirmDialog<'a, S: 'static> {
    key: &'a str,
    title: &'a str,
    message: &'a str,
    kind: ConfirmKind,
    badge: Option<&'a str>,
    code_preview: Option<&'a str>,
    description: Option<&'a str>,
    confirm_label: Option<&'a str>,
    cancel_label: Option<&'a str>,
    copied: bool,
    desktop_warning_style: bool,
    desktop_layout: bool,
    open_epoch: Option<u64>,
    body_max_height: Option<f32>,
    extra_content: Option<El>,
    confirm_disabled: bool,
    cancel_key: Option<&'a str>,
    confirm_key: Option<&'a str>,
    preview_copy_key: Option<&'a str>,
    preview_text_key: Option<&'a str>,
    on_confirm: Option<ConfirmFn<S>>,
    on_cancel: Option<ConfirmFn<S>>,
    on_preview_copy: Option<ConfirmFn<S>>,
}

#[allow(dead_code)] // ui base; the hooks/ and view tracks reach it
impl<'a, S: 'static> ConfirmDialog<'a, S> {
    /// React's required props (`open` is the caller's: nothing paints while
    /// the host has no pending request).
    pub fn new(key: &'a str, title: &'a str, message: &'a str) -> Self {
        Self {
            key,
            title,
            message,
            kind: ConfirmKind::Warning,
            badge: None,
            code_preview: None,
            description: None,
            confirm_label: None,
            cancel_label: None,
            copied: false,
            desktop_warning_style: false,
            desktop_layout: false,
            open_epoch: None,
            body_max_height: None,
            extra_content: None,
            confirm_disabled: false,
            cancel_key: None,
            confirm_key: None,
            preview_copy_key: None,
            preview_text_key: None,
            on_confirm: None,
            on_cancel: None,
            on_preview_copy: None,
        }
    }

    /// React `kind` (default warning).
    pub fn kind(mut self, kind: ConfirmKind) -> Self {
        self.kind = kind;
        self
    }

    /// React `badge`.
    pub fn badge(mut self, badge: &'a str) -> Self {
        self.badge = Some(badge);
        self
    }

    /// React `codePreview`.
    pub fn code_preview(mut self, preview: &'a str) -> Self {
        self.code_preview = Some(preview);
        self
    }

    /// React `description`.
    pub fn description(mut self, description: &'a str) -> Self {
        self.description = Some(description);
        self
    }

    /// React `confirmLabel` (defaults to `t('common.confirm')`).
    pub fn confirm_label(mut self, label: &'a str) -> Self {
        self.confirm_label = Some(label);
        self
    }

    /// React `cancelLabel` (defaults to `t('common.cancel')`).
    pub fn cancel_label(mut self, label: &'a str) -> Self {
        self.cancel_label = Some(label);
        self
    }

    /// The copied-flag projection (React `useCopyFeedback`).
    pub fn copied(mut self, copied: bool) -> Self {
        self.copied = copied;
        self
    }

    /// Match the desktop ConfirmDialog warning panel and footer.
    pub(crate) fn desktop_warning_style(mut self) -> Self {
        self.desktop_warning_style = true;
        self
    }

    pub(crate) fn desktop_layout(mut self) -> Self {
        self.desktop_layout = true;
        self
    }

    pub(crate) fn open_epoch(mut self, epoch: u64) -> Self {
        self.open_epoch = Some(epoch);
        self
    }

    pub(crate) fn body_max_height(mut self, height: f32) -> Self {
        self.body_max_height = Some(height);
        self
    }

    pub(crate) fn extra_content(mut self, content: Option<El>) -> Self {
        self.extra_content = content;
        self
    }

    pub(crate) fn confirm_disabled(mut self, disabled: bool) -> Self {
        self.confirm_disabled = disabled;
        self
    }

    /// Preserve a caller's existing stable keys while reusing the shared
    /// footer layout.
    pub(crate) fn footer_keys(mut self, cancel: &'a str, confirm: &'a str) -> Self {
        self.cancel_key = Some(cancel);
        self.confirm_key = Some(confirm);
        self
    }

    /// Preserve a caller's existing stable key for the preview copy control.
    pub(crate) fn preview_copy_key(mut self, key: &'a str) -> Self {
        self.preview_copy_key = Some(key);
        self
    }

    /// Preserve a caller's existing stable key for the preview text.
    pub(crate) fn preview_text_key(mut self, key: &'a str) -> Self {
        self.preview_text_key = Some(key);
        self
    }

    /// The confirm action (footer OK).
    pub fn on_confirm(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_confirm_tx(move |state, _| f(state))
    }

    pub(crate) fn on_confirm_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(f));
        self
    }

    /// The cancel action (footer, header close, Esc, scrim).
    pub fn on_cancel(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_cancel_tx(move |state, _| f(state))
    }

    pub(crate) fn on_cancel_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    /// A guarded preview copy action. The callback checks the owning request
    /// before writing to the clipboard.
    pub(crate) fn on_preview_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_preview_copy = Some(Rc::new(f));
        self
    }

    /// Paint the modal into `layer` (React `max-w-lg` = 512px = 384pt).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let k = crate::ui::kit::kit(dark);
        let desktop_style = self.desktop_layout
            || (self.desktop_warning_style && self.kind == ConfirmKind::Warning);
        let mut desktop_paint = (*k).clone();
        if desktop_style {
            desktop_paint.c.bg_base = k.c.layer_02;
        }
        let panel_kit = if desktop_style { &desktop_paint } else { k };
        let mut dialog = Dialog::new(self.key, self.title)
            .open(true)
            .width(384.0) // React max-w-lg
            .fit()
            .body_pad((15.0, 12.0)); // Preserve legacy callers' existing metrics.
        if let Some(epoch) = self.open_epoch {
            dialog = dialog.open_epoch(epoch);
        }
        if desktop_style {
            dialog = dialog
                .width(512.0)
                .header_pad((20.0, 17.5))
                .body_pad((20.0, 16.0))
                .footer_height(57.0);
        }
        if let Some(height) = self.body_max_height {
            dialog = dialog.body_max_height(height);
        }

        // Footer: ghost cancel + danger/submit confirm (React h-8 px-3 text-xs).
        let mut cancel = Button::new(self.cancel_label.unwrap_or_else(|| t("common.cancel")))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large);
        if let Some(on_cancel) = &self.on_cancel {
            let on_cancel = Rc::clone(on_cancel);
            cancel = cancel.on_press_tx(move |s: &mut S, tx| on_cancel(s, tx));
        }
        let cancel = if desktop_style {
            desktop_footer_button(
                cancel,
                self.cancel_label.unwrap_or_else(|| t("common.cancel")),
                k,
            )
        } else {
            cancel.build(k)
        };
        let cancel_key = self.cancel_key.unwrap_or("confirm-dialog-cancel");
        let mut cancel = cancel.key(cancel_key);
        if let Some(action) = self.on_cancel.clone().filter(|_| desktop_style) {
            cancel = focused_enter(cancel, cancel_key.to_owned(), move |state: &mut S, tx| {
                action(state, tx)
            });
        }
        dialog = dialog.footer(cancel);

        let mut confirm = Button::new(self.confirm_label.unwrap_or_else(|| t("common.confirm")))
            .variant(match self.kind {
                ConfirmKind::Warning => ButtonVariant::Danger,
                ConfirmKind::Info if desktop_style => ButtonVariant::Neutral,
                ConfirmKind::Info => ButtonVariant::Submit,
            })
            .control_size(ControlSize::Large)
            .disabled(self.confirm_disabled);
        if let Some(on_confirm) = &self.on_confirm {
            let on_confirm = Rc::clone(on_confirm);
            confirm = confirm.on_press_tx(move |s: &mut S, tx| on_confirm(s, tx));
        }
        let label = self.confirm_label.unwrap_or_else(|| t("common.confirm"));
        let confirm = if desktop_style && self.kind == ConfirmKind::Warning {
            desktop_warning_footer_button(confirm, label, k)
        } else if desktop_style {
            desktop_footer_button(confirm, label, &crate::ui::kit::primary_kit(dark))
        } else {
            confirm.build(k)
        };
        let confirm_key = self.confirm_key.unwrap_or("confirm-dialog-ok");
        let mut confirm = confirm.key(confirm_key);
        if let Some(action) = self
            .on_confirm
            .clone()
            .filter(|_| desktop_style && !self.confirm_disabled)
        {
            confirm = focused_enter(confirm, confirm_key.to_owned(), move |state: &mut S, tx| {
                action(state, tx)
            });
        }
        dialog = dialog.footer(confirm);

        dialog = dialog.child(
            self.body(k, dark, desktop_style)
                .children(self.extra_content),
        );

        let on_cancel = self.on_cancel.clone();
        let dismiss = move |s: &mut S, tx: &mut Tx| {
            if let Some(on_cancel) = &on_cancel {
                on_cancel(s, tx);
            }
        };
        dialog = if desktop_style && self.on_cancel.is_some() {
            dialog.on_close_tx_with_focused_enter(dismiss)
        } else {
            dialog.on_close_tx(dismiss)
        };
        dialog.build(panel_kit, layer);
    }

    /// The message block and the optional code preview (React space-y-3).
    fn body(&self, k: &Kit, dark: bool, desktop_style: bool) -> El {
        let mut body = col().key(format!("{}-body", self.key)).w_full().gap(12.0);

        // Message row: warning glyph + message (+ badge); description below.
        let mut text_col = col().key(format!("{}-message", self.key)).gap(4.0).w_full();
        let mut message_row = row()
            .key(format!("{}-message-row", self.key))
            .gap(8.0)
            .center_y();
        if desktop_style {
            message_row = message_row.gap(12.0).items_start();
        }
        if self.kind == ConfirmKind::Warning {
            let glyph = icon(
                &ICON_ALERT_TRIANGLE,
                if desktop_style { 20.0 } else { 15.0 },
            )
            .color(k.c.warning.fg);
            message_row = message_row.child(if desktop_style { glyph.mt(2.0) } else { glyph });
        }
        let message = text(self.message.to_owned())
            // Keep the message itself addressable in the accessibility tree.
            .key(format!("{}-message-text", self.key))
            .font(if desktop_style {
                TextStyle::new(14.0, 400.0).lh(20.0)
            } else {
                type_sm()
            })
            .color(k.c.text_muted);
        message_row = message_row.child(if desktop_style {
            message.grow(1.0).min_w(0.0).wrap()
        } else {
            message
        });
        if let Some(badge) = self.badge {
            message_row = message_row.child(
                text(badge.to_owned())
                    .key(format!("{}-badge", self.key))
                    .font(type_10_medium())
                    .color(k.c.warning.fg)
                    .px(6.0)
                    .py(1.5)
                    .radius(9.0) // React rounded-full
                    .fill(k.c.warning.bg),
            );
        }
        text_col = text_col.child(message_row);
        if let Some(description) = self.description {
            let description = text(description.to_owned())
                // React's `{description && <p>{description}</p>}`.
                .key(format!("{}-description", self.key))
                .font(if desktop_style {
                    TextStyle::new(12.0, 400.0).lh(16.0)
                } else {
                    type_xs()
                })
                .color(k.c.text_muted);
            text_col = text_col.child(if desktop_style {
                description.wrap()
            } else {
                description
            });
        }
        body = body.child(
            row()
                .key(format!("{}-message-wrap", self.key))
                .gap(12.0)
                .items_start()
                .child(text_col),
        );

        // Code preview: bordered box, header (truncation note + copy), pre.
        if let Some(preview) = self.code_preview {
            let (text_out, truncated) = truncate_code_preview(preview);
            body = body.child(self.preview_box(k, dark, preview, text_out, truncated));
        }
        body
    }

    fn preview_box(
        &self,
        k: &Kit,
        dark: bool,
        preview: &str,
        text_out: String,
        truncated: bool,
    ) -> El {
        let mut header = row()
            .key(format!("{}-preview-head", self.key))
            .w_full()
            .justify_between()
            .center_y()
            .py(4.5) // React py-1.5
            .px(9.0);
        if truncated {
            header = header.child(
                text(
                    t("query.editor.executionConfirm.previewTruncated")
                        .replace("{lines}", &CODE_PREVIEW_MAX_LINES.to_string()),
                )
                // React's truncation `<span>`: keyed for the same reason.
                .key(format!("{}-preview-note", self.key))
                .font(type_10())
                .color(k.c.text_muted),
            );
        }
        let mut copy = CopyButton::new(
            self.preview_copy_key.unwrap_or("confirm-dialog-copy-sql"),
            preview,
        )
        .label(t("query.editor.executionConfirm.copySql"))
        .copied(self.copied);
        if let Some(action) = &self.on_preview_copy {
            let action = Rc::clone(action);
            copy = copy.on_copy_guarded_tx(move |state: &mut S, tx| action(state, tx));
        }
        header = header.child(copy.build::<S>(dark));

        col()
            .key(format!("{}-preview", self.key))
            .w_full()
            .radius(4.5) // React rounded-md
            .border(0.75, k.c.border_base)
            .fill(k.c.layer_01)
            .child(header)
            .child(
                col()
                    .key(format!("{}-preview-pre", self.key))
                    .w_full()
                    .padding(9.0) // React p-3
                    .child(
                        text(if truncated {
                            format!("{text_out}\n…")
                        } else {
                            text_out
                        })
                        .key(
                            self.preview_text_key
                                .map(str::to_owned)
                                .unwrap_or_else(|| format!("{}-preview-text", self.key)),
                        )
                        .font(type_xs().mono()) // React font-mono text-xs
                        .color(k.c.text_muted),
                    ),
            )
    }
}

pub(crate) fn desktop_warning_footer_button(button: Button, label: &str, k: &Kit) -> El {
    let mut danger = k.clone();
    danger.c.bg_button_neutral = k.c.danger.fg;
    danger.c.danger.fg = k.c.submit_fg;
    danger.c.hover = rune::Color::BLACK.alpha(0.10);
    danger.c.pressed = rune::Color::BLACK.alpha(0.16);
    danger.elevation.button_neutral.clear();
    desktop_footer_button(button, label, &danger)
}

pub(crate) fn desktop_footer_button(button: Button, label: &str, k: &Kit) -> El {
    let label = label.to_owned();
    button
        .label_with(move |_, ink| {
            text(label)
                .key("label")
                .font(TextStyle::new(12.0, 500.0).lh(16.0))
                .color(ink)
        })
        .build(k)
        .h(32.0)
        .px(12.0)
        .radius(6.0)
}

/// React `text-sm` (14px → 10.5pt).
fn type_sm() -> TextStyle {
    TextStyle::new(10.5, 400.0)
}

/// React `text-xs` (12px → 9pt).
fn type_xs() -> TextStyle {
    TextStyle::new(9.0, 400.0)
}

/// React `text-[10px]` default weight.
fn type_10() -> TextStyle {
    TextStyle::new(7.5, 400.0)
}

/// React `text-[10px] font-medium` (the badge).
fn type_10_medium() -> TextStyle {
    TextStyle::new(7.5, 500.0)
}
