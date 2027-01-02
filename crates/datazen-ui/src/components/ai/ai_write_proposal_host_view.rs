
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{Color, ScrollSpec};

use super::ai_write_proposal_host::{
    AiWriteApplyReceipt, AiWriteProposal, AiWriteProposalHostState,
};
use crate::icons::{ICON_SHIELD_ALERT, ICON_SHIELD_CHECK};
use crate::ui::dialog::{focused_enter, keyboard_scroll};

const PANEL_RADIUS: f32 = 8.0;
const PANEL_WIDTH: f32 = 672.0;
const SCRIM_ALPHA: f32 = 0.4;
const BODY_MAX_HEIGHT: f32 = 400.0;
const SQL_MAX_HEIGHT: f32 = 224.0;
const DIFF_MAX_HEIGHT: f32 = 160.0;
const META_LABEL_WIDTH: f32 = 76.0;
const FOOTER_HEIGHT: f32 = 61.0;
pub struct AiWriteProposalHost<'a, S: 'static> {
    state: &'a AiWriteProposalHostState,
    host: Option<Rc<dyn Fn(&mut S) -> &mut AiWriteProposalHostState>>,
}

impl<'a, S: 'static> AiWriteProposalHost<'a, S> {
    pub fn new(state: &'a AiWriteProposalHostState) -> Self {
        Self { state, host: None }
    }

    pub fn host_mut(
        mut self,
        f: impl Fn(&mut S) -> &mut AiWriteProposalHostState + 'static,
    ) -> Self {
        self.host = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.is_visible() {
            return;
        }
        if let Some(current) = self.state.current() {
            layer.push(self.backdrop(dark, current));
        } else {
            if let Some(receipt) = self.state.receipt() {
                layer.push(self.receipt_toast(dark, receipt));
            }
            if let Some(message) = self.state.audit_error() {
                layer.push(self.audit_toast(dark, message));
            }
        }
    }

    fn backdrop(&self, dark: bool, current: &AiWriteProposal) -> El {
        let k = kit(dark);
        let state = self.state;
        let epoch = state.open_epoch();
        let panel = col()
            .key("ai-write-proposal-dialog")
            .role("dialog")
            .label(t("ai.write.title").to_string())
            .w_full()
            .max_w(PANEL_WIDTH)
            .framed(k, PANEL_RADIUS, k.c.bg_base)
            .padding(1.0)
            .child(self.header(dark, current))
            .child(self.body(dark, current, epoch))
            .child(self.footer(dark, current));
        let panel = k.elevate(panel, &k.elevation.overlay);
        let backdrop = col()
            .key("ai-write-proposal-backdrop")
            .cover_parent()
            .padding(16.0)
            .center()
            .fill(Color::BLACK.alpha(SCRIM_ALPHA))
            .child(panel)
            .children(
                state
                    .audit_error()
                    .map(|message| self.audit_toast(dark, message)),
            );
        let access = self.host.clone();
        let id = current.proposal_id.clone();
        backdrop.modal(false, move |state: &mut S| {
            if let Some(access) = &access {
                access(state).deny_current(&id);
            }
        })
    }

    fn header(&self, dark: bool, current: &AiWriteProposal) -> El {
        let k = kit(dark);
        let state = self.state;
        let (icon, tint) = if current.production_protected {
            (&ICON_SHIELD_ALERT, k.c.danger.icon)
        } else {
            (&ICON_SHIELD_CHECK, k.c.text_accent)
        };
        let remaining = if state.expired() {
            t("ai.write.expired").to_string()
        } else {
            t("ai.write.remaining").replace("{seconds}", &state.remaining_seconds().to_string())
        };
        crate::ui::layout::full_row("ai-write-proposal-header")
            .px(16.0)
            .py(11.5)
            .items_center()
            .gap(8.0)
            .border(1.0, k.c.border_muted)
            .child(
                rune::icon(icon, 16.0)
                    .color(tint)
                    .key("ai-write-proposal-shield"),
            )
            .child(
                col()
                    .flex_width()
                    .gap(2.0)
                    .child(
                        k.base_text(t("ai.write.title"), k.ty.ui_medium.lh(20.0))
                            .key("ai-write-proposal-title")
                            .truncate(),
                    )
                    .child(
                        k.muted_text(t("ai.write.description"), k.ty.text_xsmall.lh(16.0))
                            .wrap(),
                    ),
            )
            .child(typography::caption(k, remaining).key("ai-write-proposal-remaining"))
    }

    fn body(&self, dark: bool, current: &AiWriteProposal, epoch: u64) -> El {
        let k = kit(dark);
        let body_key = format!("ai-write-proposal-body-{epoch}");
        let mut body = crate::ui::layout::full_column(body_key.clone())
            .px(16.0)
            .py(12.0)
            .scroll(ScrollSpec::default())
            .max_h(BODY_MAX_HEIGHT)
            .child(self.meta_grid(dark, current).mb(12.0));
        if current.production_protected {
            body = body.child(
                crate::ui::layout::full_column("ai-write-proposal-production-warning")
                    .px(12.0)
                    .py(8.0)
                    .radius(6.0)
                    .fill(k.c.danger.bg)
                    .border(1.0, k.c.danger.border)
                    .mb(12.0)
                    .child(
                        k.error_text(t("ai.write.productionWarning"), k.ty.text_xsmall.lh(16.0))
                            .wrap(),
                    ),
            );
        } else if !current.apply_allowed {
            body = body.child(
                crate::ui::layout::full_column("ai-write-proposal-readonly-warning")
                    .px(12.0)
                    .py(8.0)
                    .radius(6.0)
                    .fill(k.c.warning.bg)
                    .border(1.0, k.c.warning.border)
                    .mb(12.0)
                    .child(
                        k.warning_text(t("ai.write.readOnlyWarning"), k.ty.text_xsmall.lh(16.0))
                            .wrap(),
                    ),
            );
        }
        body = body
            .child(
                k.base_text(t("ai.write.exactSql"), k.ty.text_xsmall_medium.lh(16.0))
                    .mb(4.0),
            )
            .child(
                Self::preview(
                    k,
                    "ai-write-proposal-sql",
                    t("ai.write.exactSql"),
                    &current.sql,
                    SQL_MAX_HEIGHT,
                )
                .mb(12.0),
            );
        if let Some(diff) = &current.diff {
            body = body
                .child(
                    k.base_text(t("ai.write.diff"), k.ty.text_xsmall_medium.lh(16.0))
                        .mb(4.0),
                )
                .child(
                    Self::preview(
                        k,
                        "ai-write-proposal-diff",
                        t("ai.write.diff"),
                        diff,
                        DIFF_MAX_HEIGHT,
                    )
                    .mb(12.0),
                );
        }
        body = body
            .child(
                k.base_text(t("ai.write.impact"), k.ty.text_xsmall_medium.lh(16.0))
                    .mb(4.0),
            )
            .child(self.impact_box(dark, current));
        body.push_some(self.state.error(), |error| {
            typography::error_caption(k, error.to_string())
                .key("ai-write-proposal-error")
                .wrap()
        });
        keyboard_scroll::<S>(body, body_key, t("ai.write.title"))
    }

    fn preview(
        k: &rune_kit::Kit,
        key: &'static str,
        label: &'static str,
        content: &str,
        max_height: f32,
    ) -> El {
        let viewport = crate::ui::layout::flexible_column(key)
            .px(12.0)
            .py(8.0)
            .framed(k, 6.0, k.c.layer_02)
            .scroll(ScrollSpec::default())
            .max_h(max_height)
            .child(
                k.base_text(content.to_owned(), k.ty.mono.lh(16.0))
                    .key(format!("{key}-text"))
                    .fit_width()
                    .wrap(),
            );
        keyboard_scroll::<S>(viewport, key.to_owned(), label)
    }

    fn meta_grid(&self, dark: bool, current: &AiWriteProposal) -> El {
        let k = kit(dark);
        let database = if current.database.is_empty() {
            t("ai.write.noDatabase").to_string()
        } else {
            current.database.clone()
        };
        let mut grid = col().w_full().gap(4.0);
        for (label, value, key) in [
            (
                t("ai.write.connection"),
                current.connection_id.clone(),
                "ai-write-proposal-connection",
            ),
            (
                t("ai.write.database"),
                database,
                "ai-write-proposal-database",
            ),
        ] {
            grid = grid.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .child(
                        k.muted_text(label, k.ty.text_xsmall.lh(16.0))
                            .w(META_LABEL_WIDTH),
                    )
                    .child(
                        k.base_text(value, k.ty.text_xsmall.lh(16.0))
                            .key(key)
                            .wrap(),
                    ),
            );
        }
        grid.child(
            row()
                .w_full()
                .gap(12.0)
                .child(
                    k.muted_text(t("ai.write.hash"), k.ty.text_xsmall.lh(16.0))
                        .w(META_LABEL_WIDTH),
                )
                .child(
                    k.base_text(current.sql_hash.clone(), k.ty.mono.lh(16.0))
                        .truncate()
                        .help_when_truncated(current.sql_hash.clone()),
                ),
        )
    }

    fn impact_box(&self, dark: bool, current: &AiWriteProposal) -> El {
        let k = kit(dark);
        let impact = &current.impact;
        let mut counts =
            t("ai.write.statements").replace("{count}", &impact.statement_count.to_string());
        if !impact.tables.is_empty() {
            counts.push_str(" · ");
            counts.push_str(&t("ai.write.tables").replace("{tables}", &impact.tables.join(", ")));
        }
        let mut box_el = crate::ui::layout::full_column("ai-write-proposal-impact")
            .px(12.0)
            .py(8.0)
            .framed(k, 6.0, k.c.layer_02)
            .gap(4.0)
            .child(
                k.base_text(impact.summary.clone(), k.ty.text_xsmall.lh(16.0))
                    .key("ai-write-proposal-summary")
                    .wrap(),
            )
            .child(k.muted_text(counts, k.ty.text_xsmall.lh(16.0)).wrap());
        if impact.destructive || !impact.has_where {
            let warning = if impact.destructive {
                t("ai.write.destructiveWarning")
            } else {
                t("ai.write.noWhereWarning")
            };
            box_el = box_el.child(k.error_text(warning, k.ty.text_xsmall.lh(16.0)).wrap());
        }
        box_el
    }

    fn footer(&self, dark: bool, current: &AiWriteProposal) -> El {
        let k = kit(dark);
        let state = self.state;
        let deny_label = t("ai.write.deny").to_string();
        let mut deny = button::extra_large(deny_label.clone(), ButtonVariant::Ghost)
            .help(deny_label)
            .disabled(state.responding())
            .build_keyed(k, "ai-write-proposal-deny");
        let allow_label = t("ai.write.allowOnce").to_string();
        let mut allow = button::extra_large(allow_label.clone(), ButtonVariant::Submit)
            .help(allow_label)
            .disabled(state.responding() || state.expired() || !current.apply_allowed)
            .build_keyed(k, "ai-write-proposal-allow");
        if let Some(access) = &self.host {
            let deny_press = Rc::clone(access);
            let deny_keyed = Rc::clone(access);
            let deny_id = current.proposal_id.clone();
            let deny_key_id = deny_id.clone();
            deny = focused_enter(
                deny.autofocus()
                    .on_press(move |state: &mut S| deny_press(state).deny_current(&deny_id)),
                "ai-write-proposal-deny".to_owned(),
                move |state: &mut S, _| deny_keyed(state).deny_current(&deny_key_id),
            );
            let allow_press = Rc::clone(access);
            let allow_keyed = Rc::clone(access);
            let allow_id = current.proposal_id.clone();
            let allow_key_id = allow_id.clone();
            allow = focused_enter(
                allow.on_press(move |state: &mut S| allow_press(state).allow_current(&allow_id)),
                "ai-write-proposal-allow".to_owned(),
                move |state: &mut S, _| allow_keyed(state).allow_current(&allow_key_id),
            );
        }
        crate::ui::layout::full_row("ai-write-proposal-footer")
            .h(FOOTER_HEIGHT)
            .px(16.0)
            .py(12.0)
            .center_y()
            .justify_end()
            .gap(8.0)
            .border(1.0, k.c.border_muted)
            .child(deny)
            .child(allow)
    }

    fn receipt_toast(&self, dark: bool, receipt: &AiWriteApplyReceipt) -> El {
        let k = kit(dark);
        let message = match receipt.row_count {
            Some(count) => t("ai.write.applied").replace("{count}", &count.to_string()),
            None => t("ai.write.appliedUnknown").to_string(),
        };
        let dismiss_label = t("ai.write.dismiss").to_string();
        let mut dismiss = button::small(dismiss_label.clone(), ButtonVariant::Ghost)
            .help(dismiss_label)
            .build_keyed(k, "ai-write-applied-receipt-dismiss");
        if let Some(access) = &self.host {
            let access = Rc::clone(access);
            dismiss =
                super::chat_actions::activate(dismiss, move |s, _| access(s).dismiss_receipt());
        }
        let toast = row()
            .key("ai-write-applied-receipt")
            .px(16.0)
            .py(8.0)
            .items_center()
            .gap(12.0)
            .framed(k, 6.0, k.c.bg_base)
            .child(typography::caption(k, message).wrap())
            .child(dismiss);
        let toast = k.elevate(toast, &k.elevation.floating);
        row()
            .key("ai-write-applied-receipt-strip")
            .pin(Some(0.0), None, Some(0.0), Some(16.0))
            .justify_center()
            .child(toast)
    }

    fn audit_toast(&self, dark: bool, message: &str) -> El {
        let k = kit(dark);
        let dismiss_label = t("ai.write.dismiss").to_string();
        let mut dismiss = button::small(dismiss_label.clone(), ButtonVariant::Ghost)
            .help(dismiss_label)
            .build_keyed(k, "ai-write-audit-error-dismiss");
        if let Some(access) = &self.host {
            let access = Rc::clone(access);
            dismiss =
                super::chat_actions::activate(dismiss, move |s, _| access(s).dismiss_audit_error());
        }
        let toast = row()
            .key("ai-write-audit-error")
            .px(12.0)
            .py(8.0)
            .items_center()
            .gap(12.0)
            .radius(6.0)
            .fill(k.c.danger.bg)
            .border(1.0, k.c.danger.border)
            .child(typography::error_caption(k, message.to_string()).wrap())
            .child(dismiss);
        let toast = k.elevate(toast, &k.elevation.floating);
        row()
            .key("ai-write-audit-error-strip")
            .pin(None, None, Some(16.0), Some(16.0))
            .child(toast)
    }
}
