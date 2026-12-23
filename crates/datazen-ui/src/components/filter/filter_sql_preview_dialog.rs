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

use std::rc::Rc;
use std::time::Duration;

use rune::{col, row, text, El, ScrollSpec, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_COPY};
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::Dialog;
use crate::ui::kit::kit;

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

/// `CountStrategy` from `packages/backend-client` (`datazen_driver_api` owns the
/// Rust kernel form, which `datazen-ui` does not depend on).
#[allow(dead_code)]
// mirror; consumer: the filter panel dialog. Delete when it wires the preview and imports the DTO from datazen-ui-api.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountStrategy {
    Exact,
    Estimated,
    Unsupported,
}

impl CountStrategy {
    /// The wire value (`#[serde(rename_all = "camelCase")]`) and the i18n suffix.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Estimated => "estimated",
            Self::Unsupported => "unsupported",
        }
    }
}

/// `TableReadPreviewSql` from `packages/backend-client`, mirrored minimally.
#[allow(dead_code)]
// mirror; consumer: the filter panel dialog. Delete when it wires the preview and imports the DTO from datazen-ui-api.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableReadPreviewSql {
    pub data_sql: String,
    pub count_sql: Option<String>,
    pub exact_count_sql: String,
    pub count_kind: CountStrategy,
}

type Close<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type CopyGuard<S> = Rc<dyn Fn(&S) -> bool>;
type Copied<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

/// One labelled statement, in the order React pushes them.
struct Statement {
    key: &'static str,
    label: String,
    sql: String,
}

/// Builder for the dialog. `S` is the host state that owns the copied deadline.
#[allow(dead_code)] // consumer: the filter panel dialog (not wired). Remove when that view composes this port.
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

#[allow(dead_code)] // consumer: the filter panel dialog (not wired). Remove with the builder.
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

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn open_epoch(mut self, epoch: u64) -> Self {
        self.open_epoch = epoch;
        self
    }

    /// The preview answer; `None` while the round trip is in flight.
    pub fn preview(mut self, preview: Option<&'a TableReadPreviewSql>) -> Self {
        self.preview = preview;
        self
    }

    /// Why the preview failed, when it did — the statements stay hidden.
    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// Caller computes `now < copied_until` from the deadline its hook records.
    pub fn copied(mut self, copied: bool) -> Self {
        self.copied = copied;
        self
    }

    /// The dialog's Escape / header-close / footer-Close handler.
    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close = Some(Rc::new(move |s, _| f(s)));
        self
    }

    pub(crate) fn on_close_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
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
    fn statements(&self) -> Vec<Statement> {
        let Some(preview) = self.preview else {
            return Vec::new();
        };
        let mut statements = vec![Statement {
            key: "filter-sql-preview-data",
            label: t("filter.previewSqlData").to_owned(),
            sql: preview.data_sql.clone(),
        }];
        // React's `if (preview.countSql)` is falsy for `""` as well as `null`:
        // an empty string is not a statement and must not render a block.
        if let Some(sql) = preview.count_sql.as_deref().filter(|sql| !sql.is_empty()) {
            let kind_key = format!("filter.previewSqlKind.{}", preview.count_kind.as_str());
            let kind = t(&kind_key);
            statements.push(Statement {
                key: "filter-sql-preview-count",
                label: format!("{} · {}", t("filter.previewSqlCount"), kind),
                sql: sql.to_owned(),
            });
        }
        statements.push(Statement {
            key: "filter-sql-preview-exact-count",
            label: t("filter.previewSqlExactCount").to_owned(),
            sql: preview.exact_count_sql.clone(),
        });
        statements
    }

    /// React's `copyAll`: `-- <label>\n<sql>` blocks joined by a blank line.
    fn copy_all_text(&self) -> String {
        self.statements()
            .iter()
            .map(|s| format!("-- {}\n{}", s.label, s.sql))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Build into the app's layer. A closed dialog mounts nothing (the base's
    /// rule, matching `rune_kit::Dialog`).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let mut appearance = kit(dark).clone();
        appearance.c.bg_base = appearance.c.surface_weak;
        appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
        appearance.c.submit_highlight = appearance.c.bg_accent.alpha(0.0);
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

        let mut body = col()
            .key("filter-sql-preview-statements")
            .w_full()
            .gap(12.0);
        for statement in &statements {
            let label = text(statement.label.clone())
                .key(format!("{}-label", statement.key))
                .font(rune::TextStyle::new(12.0, 500.0).lh(16.0))
                .color(k.c.text_muted);
            // `<pre className="max-h-48 overflow-auto ... whitespace-pre-wrap
            // break-words">`: monospace, selectable, wrapping, capped and
            // scrollable so one long statement never pushes the footer away.
            let pre = col()
                .key(statement.key)
                .w_full()
                .min_w(0.0)
                .max_h(PRE_MAX_HEIGHT)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .radius(9.0)
                .fill(k.c.surface_weak)
                .border(1.0, k.c.border_muted)
                .px(13.0)
                .py(9.0)
                .child(
                    text(statement.sql.clone())
                        .key(format!("{}-text", statement.key))
                        .font(k.ty.mono.lh(16.0))
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap_anywhere(),
                );
            body = body.child(
                col()
                    .key(format!("{}-block", statement.key))
                    .w_full()
                    .min_w(0.0)
                    .gap(4.0)
                    .child(label)
                    .child(pre),
            );
        }
        if !has_preview && !has_error {
            body = body.child(
                row()
                    .key("filter-sql-preview-loading-region")
                    .w_full()
                    .min_w(0.0)
                    .py(LOADING_PAD_Y)
                    .center()
                    .child(
                        text(t("filter.previewSqlLoading"))
                            .key("filter-sql-preview-loading")
                            .font(k.ty.small)
                            .color(k.c.text_muted),
                    ),
            );
        }
        dialog = dialog.child(body);

        // Footer, React order: secondary Close then primary Copy.
        let footer_button = |label: &str, variant| {
            let label = label.to_owned();
            Button::new(label.clone())
                .variant(variant)
                .control_size(ControlSize::Large)
                .label_with(move |_, ink| {
                    text(label)
                        .key("label")
                        .font(rune::TextStyle::new(13.0, 600.0).lh(20.0))
                        .color(ink)
                })
        };
        let mut close = footer_button(t("common.close"), ButtonVariant::Outline)
            .build(k)
            .key("filter-sql-preview-close")
            .h(36.0)
            .px(18.0)
            .radius(9.0);
        if let Some(handler) = self.on_close.clone() {
            let pointer = handler.clone();
            close = crate::ui::dialog::focused_enter(
                close.on_press_tx(move |s: &mut S, tx| pointer(s, tx)),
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
            .build(k)
            .key("filter-sql-preview-copy")
            .h(36.0)
            .px(18.0)
            .gap(8.0)
            .radius(9.0);
        let mut copy = copy;
        if has_preview {
            let composed = self.copy_all_text();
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
            copy = crate::ui::dialog::focused_enter(
                copy.on_press_tx(activate.clone()),
                "filter-sql-preview-copy".into(),
                activate,
            );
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
