//! The SQL preview dialog, ported 1:1 from
//! `packages/frontend/src/components/filter/FilterSqlPreviewDialog.tsx` (DB-15).
//!
//! Every statement shown here is text the backend's own read path assembled;
//! this component never builds SQL. The exact `COUNT(*)` is always shown — an
//! estimate falls back to it, so the preview presents both the plan and the
//! rescue.
//!
//! ## Immediate-mode adaptation
//!
//! React's local `copied` state lives in the host state `S`: callers pass
//! `copied(bool)` (computed as `now < copied_until`) and an `on_copy_tx` hook
//! that records `copied_until = tx.clock() + 1.5`. A press copies the composed
//! text through the host copy port (`tx.copy`), schedules a real 1500ms wake
//! (`tx.wake_after`) so the runtime produces the revert frame, then runs the
//! hook. This is the same pattern `ui::copyable::CopyButton` uses; no thread is
//! spawned and no never-expiring boolean is kept here.
//!
//! ## Keys
//!
//! | part          | key                              | React `data-testid`             |
//! |---------------|----------------------------------|---------------------------------|
//! | root          | `filter-sql-preview-dialog`      | `filter-sql-preview-dialog`     |
//! | title/close   | `<root>-title` / `-close`        | dialog header                   |
//! | body/footer   | `<root>-body` / `-footer`        | dialog slots                    |
//! | error         | `filter-sql-preview-error`       | `filter-sql-preview-error`      |
//! | data block    | `filter-sql-preview-data`        | `filter-sql-preview-data`       |
//! | count block   | `filter-sql-preview-count`       | `filter-sql-preview-count`      |
//! | exact block   | `filter-sql-preview-exact-count` | `filter-sql-preview-exact-count`|
//! | loading       | `filter-sql-preview-loading`     | `filter-sql-preview-loading`    |
//! | copy button   | `filter-sql-preview-copy`        | `filter-sql-preview-copy`       |
//!
//! ## i18n
//!
//! `filter.previewSql{Title,Description,Data,Count,ExactCount,Loading}`,
//! `filter.previewSqlKind.{exact,estimated,unsupported}`, `common.{close,copy,copied}`.
//! All exist in the locale packs; none is invented here.

use crate::ui::prelude::*;
use std::time::Duration;
use std::{borrow::Cow, rc::Rc};

use rune::ScrollSpec;

use crate::icons::{ICON_CHECK, ICON_COPY};
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::Dialog;

/// The "copied" feedback lifetime, matching React's `setTimeout(..., 1500)`
/// and `ui::copyable::COPIED_FEEDBACK_MS`.
const COPIED_FEEDBACK_MS: u64 = 1500;
/// Root key, fixed the way React fixes `testId="filter-sql-preview-dialog"`.
const ROOT_KEY: &str = "filter-sql-preview-dialog";
/// `<pre className="max-h-48 overflow-auto">` — 12rem at 16px.
const PRE_MAX_HEIGHT: f32 = 192.0;
/// Body cap keeps three statement blocks scrollable inside a 960×640 window.
const BODY_MAX_HEIGHT: f32 = 360.0;
/// React’s pending region adds 2rem on each side vertically (`py-8`).
const LOADING_PAD_Y: f32 = 32.0;

pub use datazen_ui_api::{
    NativeAppliedTablePlan as TableReadPreviewSql, NativeTablePlanCount as CountStrategy,
};

type Close<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type CopyGuard<S> = Rc<dyn Fn(&S) -> bool>;
type Copied<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

/// One labelled statement, in the order React pushes them.
struct Statement<'a> {
    key: &'static str,
    label: Cow<'static, str>,
    sql: &'a str,
}

/// Builder for the dialog. `S` is the host state that owns the copied deadline.
pub struct FilterSqlPreviewDialog<'a, S: 'static> {
    open: bool,
    open_epoch: u64,
    preview: Option<&'a TableReadPreviewSql>,
    error: Option<&'a str>,
    copied: bool,
    on_close: Option<Close<S>>,
    on_copy: Option<Copied<S>>,
    copy_guard: Option<CopyGuard<S>>,
}

impl<'a, S: 'static> FilterSqlPreviewDialog<'a, S> {
    pub fn new() -> Self {
        Self {
            open: false,
            open_epoch: 0,
            preview: None,
            error: None,
            copied: false,
            on_close: None,
            on_copy: None,
            copy_guard: None,
        }
    }

    crate::ui::setters! {
        pub open: bool;
        pub open_epoch: u64;
        /// The preview answer; `None` while the round trip is in flight.
        pub preview: Option<&'a TableReadPreviewSql>;
        /// Why the preview failed, when it did — the statements stay hidden.
        pub error: Option<&'a str>;
        /// Caller computes `now < copied_until` from the deadline its hook records.
        pub copied: bool;
    }

    crate::ui::tx_callbacks! {
        /// The dialog's Escape / header-close / footer-Close handler.
        on_close()
        pub(crate) on_close_tx;
    }

    /// Called after the copy text is written and the 1500ms wake is scheduled;
    /// record `copied_until = tx.clock() + 1.5` here (re-timing on each press).
    pub fn on_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    /// Re-check preview ownership before a delayed button callback can copy.
    pub(crate) fn copy_guard(mut self, guard: impl Fn(&S) -> bool + 'static) -> Self {
        self.copy_guard = Some(Rc::new(guard));
        self
    }

    /// React's `statements` array: data, count (only when the driver runs one),
    /// then the always-present exact count.
    fn statements(&self) -> [Option<Statement<'a>>; 3] {
        let Some(preview) = self.preview else {
            return [None, None, None];
        };
        let mut statements = [
            Some(Statement {
                key: "filter-sql-preview-data",
                label: Cow::Borrowed(t("filter.previewSqlData")),
                sql: &preview.data_sql,
            }),
            None,
            Some(Statement {
                key: "filter-sql-preview-exact-count",
                label: Cow::Borrowed(t("filter.previewSqlExactCount")),
                sql: &preview.exact_count_sql,
            }),
        ];
        // React's `if (preview.countSql)` is falsy for both `""` and `null`.
        if let Some(sql) = preview.count_sql.as_deref().filter(|sql| !sql.is_empty()) {
            let kind_key = format!("filter.previewSqlKind.{}", preview.count_kind.as_str());
            let kind = t(&kind_key);
            statements[1] = Some(Statement {
                key: "filter-sql-preview-count",
                label: Cow::Owned(format!("{} · {}", t("filter.previewSqlCount"), kind)),
                sql,
            });
        }
        statements
    }

    /// React's `copyAll`: `-- <label>\n<sql>` blocks joined by a blank line.
    /// Use the exact borrowed statements painted above, without intermediate SQL copies.
    fn copy_all_text(statements: &[Option<Statement<'_>>; 3]) -> String {
        use std::fmt::Write as _;
        let visible = statements.iter().flatten();
        let bytes = visible
            .clone()
            .map(|s| 4 + s.label.len() + s.sql.len())
            .sum::<usize>()
            + visible.clone().count().saturating_sub(1) * 2;
        let mut clipboard = String::with_capacity(bytes);
        for (index, statement) in visible.enumerate() {
            if index > 0 {
                clipboard.push_str("\n\n");
            }
            let _ = write!(clipboard, "-- {}\n{}", statement.label, statement.sql);
        }
        clipboard
    }

    /// Build into the app's layer. A closed dialog mounts nothing (the base's
    /// rule, matching `rune_kit::Dialog`).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let appearance = crate::ui::kit::dialog_kit(dark);
        let k = &appearance;
        let statements = self.statements();
        let has_error = self.error.is_some_and(|message| !message.is_empty());
        let has_preview = self.preview.is_some();

        let mut dialog = Dialog::new(ROOT_KEY, t("filter.previewSqlTitle"))
            .open(self.open)
            .open_epoch(self.open_epoch)
            .width(576.0)
            .fit()
            .body_max_height(BODY_MAX_HEIGHT)
            .description(t("filter.previewSqlDescription"))
            .header_pad((21.0, 18.0))
            .body_pad((21.0, 17.0))
            .footer_pad((21.0, 12.0))
            .footer_height(61.0);

        // React renders the error banner independently of the statements, so a
        // stale preview would still be shown next to a fresh failure.
        if has_error {
            let banner = Banner::new("filter-sql-preview-error", self.error.unwrap_or_default())
                .variant(BannerVariant::Boxed)
                .build(k)
                .unwrap_or_else(|| col().key("filter-sql-preview-error"));
            dialog = dialog.child(banner);
        }

        let mut body = layout::stack("filter-sql-preview-statements", 12.0);
        for statement in statements.iter().flatten() {
            let label = k
                .muted_text(
                    statement.label.to_string(),
                    crate::ui::typography::SMALL_MEDIUM,
                )
                .key(format!("{}-label", statement.key));
            // `<pre className="max-h-48 overflow-auto ... whitespace-pre-wrap
            // break-words">`: monospace, selectable, wrapping, capped and
            // scrollable so one long statement never pushes the footer away.
            let pre = layout::flexible_column(statement.key)
                .max_h(PRE_MAX_HEIGHT)
                .scroll(ScrollSpec::default())
                .radius(9.0)
                .fill(k.c.surface_weak)
                .border(1.0, k.c.border_muted)
                .px(13.0)
                .py(9.0)
                .child(
                    k.base_text(statement.sql.to_owned(), k.ty.mono.lh(16.0))
                        .key(format!("{}-text", statement.key))
                        .selectable(true)
                        .wrap_anywhere(),
                );
            body = body.child(
                layout::flexible_stack(format!("{}-block", statement.key), 4.0)
                    .child(label)
                    .child(pre),
            );
        }
        if !has_preview && !has_error {
            body = body.child(
                layout::flexible_row("filter-sql-preview-loading-region")
                    .py(LOADING_PAD_Y)
                    .center()
                    .child(
                        k.muted_text(t("filter.previewSqlLoading"), k.ty.small)
                            .key("filter-sql-preview-loading"),
                    ),
            );
        }
        dialog = dialog.child(body);

        // Footer, React order: secondary Close then primary Copy.
        let footer_button = |label: &str, variant| {
            let label = label.to_owned();
            button::large(label.clone(), variant).label_with(move |_, ink| {
                styled_text(label, rune::TextStyle::new(13.0, 600.0).lh(20.0), ink).key("label")
            })
        };
        let mut close = footer_button(t("common.close"), ButtonVariant::Outline)
            .build_keyed(k, "filter-sql-preview-close")
            .h(36.0)
            .px(18.0);
        if let Some(handler) = self.on_close.clone() {
            let pointer = handler.clone();
            close = crate::ui::dialog::focused_enter(
                close.on_press(move |s: &mut S, tx: &mut rune::Tx| pointer(s, tx)),
                "filter-sql-preview-close".into(),
                move |s, tx| handler(s, tx),
            );
        }
        dialog = dialog.footer(close);

        let label = if self.copied {
            t("common.copied")
        } else {
            t("common.copy")
        };
        let glyph = if self.copied { &ICON_CHECK } else { &ICON_COPY };
        let copy = footer_button(label, ButtonVariant::Submit)
            .icon(glyph)
            .disabled(!has_preview)
            .build_keyed(k, "filter-sql-preview-copy")
            .h(36.0)
            .px(18.0)
            .gap(8.0);
        let mut copy = copy;
        if has_preview {
            let composed = Self::copy_all_text(&statements);
            let handler = self.on_copy.clone();
            let guard = self.copy_guard.clone();
            let activate = move |s: &mut S, tx: &mut Tx| {
                if guard.as_ref().is_some_and(|guard| !guard(s)) {
                    return;
                }
                tx.copy(composed.clone());
                tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
                if let Some(handler) = &handler {
                    handler(s, tx);
                }
            };
            copy = crate::ui::dialog::on_activate(copy, "filter-sql-preview-copy".into(), activate);
        } else {
            copy = copy.focusable(false);
        }
        dialog = dialog.footer(copy);

        // The header X and Escape share the footer Close handler (React's one
        // `onClose`). `Dialog` mounts nothing without it.
        let handler = self.on_close.clone();
        dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, tx| {
            if let Some(handler) = &handler {
                handler(s, tx);
            }
        });
        dialog.build(k, layer);
    }
}

#[cfg(test)]
mod tests;
