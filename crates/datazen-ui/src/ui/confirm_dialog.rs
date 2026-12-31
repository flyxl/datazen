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

use crate::ui::button;
use crate::ui::kit::solid_danger;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{col, icon, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::i18n::t;
use crate::icons::ICON_ALERT_TRIANGLE;
use crate::ui::copyable::CopyButton;
use crate::ui::dialog::{focused_enter, Dialog};

/// React `kind?: 'warning' | 'info'` (default `warning`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ConfirmKind {
    #[default]
    Warning,
    Info,
}

/// The shell recipe a confirm dialog paints: the geometry, footer pair and
/// focus contract its port carried. The base keeps the React web dialog;
/// the review recipes reproduce the shapes the hand-rolled confirms pinned,
/// so a site can retire onto the shared base without moving a pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ConfirmRecipe {
    /// React's `packages/ui` ConfirmDialog: 384 wide, `text-sm` message,
    /// a ghost cancel beside a danger/submit confirm (the hook's own look).
    #[default]
    Web,
    /// A workspace review dialog: 496 wide with a fit body, the kit's small
    /// muted message, no glyph, Enter-activated footer and dismissal (the
    /// history clear's shape).
    Review,
    /// A compact review dialog: 512 wide with a fit body, the kit's body-size
    /// muted message, no glyph, a small 32pt footer pair without Enter
    /// activation (the data-cleanup confirms' shape).
    CompactReview,
    /// A destructive settings review: 576 wide, a chrome description under
    /// the title, a host-built body, an outline cancel and a solid danger
    /// confirm 36pt tall, both Enter-activated (the tunnel delete's shape).
    SolidReview,
}

/// The recipe's footer button size: `button::large` except the compact
/// review's small pair.
fn footer_button(recipe: ConfirmRecipe, label: &str, variant: ButtonVariant) -> Button {
    if recipe == ConfirmRecipe::CompactReview {
        button::small(label, variant)
    } else {
        button::large(label, variant)
    }
}

/// React `CODE_PREVIEW_MAX_LINES`.
pub const CODE_PREVIEW_MAX_LINES: usize = 12;
/// React `CODE_PREVIEW_MAX_CHARS`.
pub const CODE_PREVIEW_MAX_CHARS: usize = 2000;

/// React `truncateCodePreview`: within both limits verbatim; otherwise the
/// first 12 lines and the truncated flag (the caller appends the ellipsis).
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
    recipe: ConfirmRecipe,
    message_style: Option<TextStyle>,
    message_key: Option<String>,
    message_hidden: bool,
    chrome_description: Option<String>,
    on_confirm: Option<ConfirmFn<S>>,
    on_cancel: Option<ConfirmFn<S>>,
    on_preview_copy: Option<ConfirmFn<S>>,
}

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
            recipe: ConfirmRecipe::default(),
            message_style: None,
            message_key: None,
            message_hidden: false,
            chrome_description: None,
            on_confirm: None,
            on_cancel: None,
            on_preview_copy: None,
        }
    }

    crate::ui::setters! {
        /// React `kind` (default warning).
        pub kind: ConfirmKind;
        /// The copied-flag projection (React `useCopyFeedback`).
        pub copied: bool;
        /// React `badge`.
        pub badge: &'a str => Some;
        /// React `codePreview`.
        pub code_preview: &'a str => Some;
        /// React `description`.
        pub description: &'a str => Some;
        /// React `confirmLabel` (defaults to `t('common.confirm')`).
        pub confirm_label: &'a str => Some;
        /// React `cancelLabel` (defaults to `t('common.cancel')`).
        pub cancel_label: &'a str => Some;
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

    crate::ui::setters! {
        pub(crate) open_epoch: u64 => Some;
        pub(crate) body_max_height: f32 => Some;
        pub(crate) extra_content: Option<El>;
        pub(crate) confirm_disabled: bool;
        /// The shell recipe (the web ConfirmDialog by default).
        pub(crate) recipe: ConfirmRecipe;
        /// The message's font, overriding the recipe's own.
        pub(crate) message_style: TextStyle => Some;
        /// The message's key, overriding the base `{key}-message-text`.
        pub(crate) message_key: String => Some;
        /// Omit the message row (a description-only or list-only body; use
        /// `chrome_description` and `extra_content` instead).
        pub(crate) message_hidden: bool;
        /// A description line in the dialog chrome under the title (React's
        /// `description` prop), instead of the body's own description block.
        pub(crate) chrome_description: impl Into<String> => Into::into => Some;
    }

    /// Preserve a caller's existing stable keys while reusing the shared
    /// footer layout.
    pub(crate) fn footer_keys(mut self, cancel: &'a str, confirm: &'a str) -> Self {
        self.cancel_key = Some(cancel);
        self.confirm_key = Some(confirm);
        self
    }

    crate::ui::setters! {
        /// Preserve a caller's existing stable key for the preview copy control.
        pub(crate) preview_copy_key: &'a str => Some;
        /// Preserve a caller's existing stable key for the preview text.
        pub(crate) preview_text_key: &'a str => Some;
    }

    crate::ui::tx_callbacks! {
        /// The confirm action (footer OK).
        on_confirm()
        pub(crate) on_confirm_tx;

        /// The cancel action (footer, header close, Esc, scrim).
        on_cancel()
        pub(crate) on_cancel_tx;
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
        let enter_footer = matches!(self.recipe, ConfirmRecipe::Review | ConfirmRecipe::SolidReview);
        let mut dialog = match self.recipe {
            ConfirmRecipe::Review => Dialog::new(self.key, self.title)
                .open(true)
                .width(496.0)
                .fit_body(180.0),
            ConfirmRecipe::CompactReview => Dialog::new(self.key, self.title)
                .open(true)
                .width(512.0)
                .fit_body(180.0),
            ConfirmRecipe::SolidReview => Dialog::new(self.key, self.title)
                .open(true)
                .width(576.0)
                .fit_body(340.0),
            // The web ConfirmDialog: React `max-w-lg` = 512px = 384pt.
            ConfirmRecipe::Web => {
                let mut dialog = Dialog::new(self.key, self.title)
                    .open(true)
                    .width(384.0)
                    .fit()
                    .body_pad((15.0, 12.0)); // Preserve legacy callers' metrics.
                if desktop_style {
                    dialog = dialog
                        .width(512.0)
                        .header_pad((20.0, 17.5))
                        .body_pad((20.0, 16.0))
                        .footer_height(57.0);
                }
                dialog
            }
        };
        if let Some(epoch) = self.open_epoch {
            dialog = dialog.open_epoch(epoch);
        }
        if let Some(description) = self.chrome_description.as_deref() {
            dialog = dialog.description(description);
        }
        if let Some(height) = self.body_max_height {
            dialog = dialog.body_max_height(height);
        }

        // Footer: ghost cancel + danger/submit confirm (React h-8 px-3 text-xs);
        // the review recipes keep their own button pair and Enter contract.
        let cancel_label = self.cancel_label.unwrap_or_else(|| t("common.cancel"));
        let mut cancel = footer_button(
            self.recipe,
            cancel_label,
            if self.recipe == ConfirmRecipe::SolidReview {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Ghost
            },
        );
        if let Some(on_cancel) = &self.on_cancel {
            let on_cancel = Rc::clone(on_cancel);
            cancel = cancel.on_press(move |s: &mut S, tx: &mut rune::Tx| on_cancel(s, tx));
        }
        let cancel = if desktop_style {
            desktop_footer_button(cancel, &cancel_label, k)
        } else if self.recipe == ConfirmRecipe::SolidReview {
            cancel.build(k).h(36.0)
        } else if self.recipe == ConfirmRecipe::CompactReview {
            cancel.build(k).h(32.0)
        } else {
            cancel.build(k)
        };
        let cancel_key = self.cancel_key.unwrap_or("confirm-dialog-cancel");
        let mut cancel = cancel.key(cancel_key);
        if let Some(action) = self
            .on_cancel
            .clone()
            .filter(|_| desktop_style || enter_footer)
        {
            cancel = focused_enter(cancel, cancel_key.to_owned(), move |state: &mut S, tx| {
                action(state, tx)
            });
        }
        dialog = dialog.footer(cancel);

        let confirm_label = self.confirm_label.unwrap_or_else(|| t("common.confirm"));
        let mut confirm = footer_button(
            self.recipe,
            confirm_label,
            match self.recipe {
                ConfirmRecipe::Review | ConfirmRecipe::CompactReview | ConfirmRecipe::SolidReview => {
                    ButtonVariant::Danger
                }
                _ => match self.kind {
                    ConfirmKind::Warning => ButtonVariant::Danger,
                    ConfirmKind::Info if desktop_style => ButtonVariant::Neutral,
                    ConfirmKind::Info => ButtonVariant::Submit,
                },
            },
        )
        .disabled(self.confirm_disabled);
        if let Some(on_confirm) = &self.on_confirm {
            let on_confirm = Rc::clone(on_confirm);
            confirm = confirm.on_press(move |s: &mut S, tx: &mut rune::Tx| on_confirm(s, tx));
        }
        let confirm = if desktop_style && self.kind == ConfirmKind::Warning {
            desktop_warning_footer_button(confirm, &confirm_label, k)
        } else if desktop_style {
            desktop_footer_button(confirm, &confirm_label, &crate::ui::kit::primary_kit(dark))
        } else if self.recipe == ConfirmRecipe::SolidReview {
            confirm.build(&solid_danger(k)).h(36.0)
        } else if self.recipe == ConfirmRecipe::CompactReview {
            confirm.build(k).h(32.0)
        } else {
            confirm.build(k)
        };
        let confirm_key = self.confirm_key.unwrap_or("confirm-dialog-ok");
        let mut confirm = confirm.key(confirm_key);
        if let Some(action) = self
            .on_confirm
            .clone()
            .filter(|_| (desktop_style || enter_footer) && !self.confirm_disabled)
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
        dialog = if (desktop_style || self.recipe == ConfirmRecipe::Review) && self.on_cancel.is_some()
        {
            dialog.on_close_tx_with_focused_enter(dismiss)
        } else {
            dialog.on_close_tx(dismiss)
        };
        dialog.build(panel_kit, layer);
    }

    /// The message block and the optional code preview (React space-y-3).
    fn body(&self, k: &Kit, dark: bool, desktop_style: bool) -> El {
        let mut body = layout::stack(format!("{}-body", self.key), 12.0);

        if !self.message_hidden {
            // Message row: warning glyph + message (+ badge); description below.
            let mut text_col = col().key(format!("{}-message", self.key)).gap(4.0).w_full();
            let mut message_row = layout::control_group(format!("{}-message-row", self.key), 8.0);
            if desktop_style {
                message_row = message_row.gap(12.0).items_start();
            }
            let review = matches!(
                self.recipe,
                ConfirmRecipe::Review | ConfirmRecipe::CompactReview | ConfirmRecipe::SolidReview
            );
            if self.kind == ConfirmKind::Warning && !review {
                let glyph = icon(
                    &ICON_ALERT_TRIANGLE,
                    if desktop_style { 20.0 } else { 15.0 },
                )
                .color(k.c.warning.fg);
                message_row = message_row.child(if desktop_style { glyph.mt(2.0) } else { glyph });
            }
            let message = text(self.message.to_owned())
                // Keep the message itself addressable in the accessibility tree.
                .key(
                    self.message_key
                        .clone()
                        .unwrap_or_else(|| format!("{}-message-text", self.key)),
                )
                .font(self.message_style.unwrap_or(if desktop_style {
                    crate::ui::typography::BODY
                } else {
                    type_sm()
                }))
                .color(k.c.text_muted);
            message_row = message_row.child(match (desktop_style, self.recipe) {
                (true, _) => message.flex_width().wrap(),
                (false, ConfirmRecipe::Review | ConfirmRecipe::CompactReview) => message.w_full().wrap(),
                _ => message,
            });
        if let Some(badge) = self.badge {
            message_row = message_row.child(
                k.warning_text(badge.to_owned(), type_10_medium())
                    .key(format!("{}-badge", self.key))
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
                    crate::ui::typography::SMALL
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
        }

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
        let mut header = layout::full_row(format!("{}-preview-head", self.key))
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

        layout::full_column(format!("{}-preview", self.key))
            .radius(4.5) // React rounded-md
            .border(0.75, k.c.border_base)
            .fill(k.c.layer_01)
            .child(header)
            .child(
                layout::full_column(format!("{}-preview-pre", self.key))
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
            styled_text(label, crate::ui::typography::SMALL_MEDIUM, ink).key("label")
        })
        .build(k)
        .h(32.0)
        .px(12.0)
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
