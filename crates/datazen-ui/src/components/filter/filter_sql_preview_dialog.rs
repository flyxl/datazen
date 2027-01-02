
use crate::ui::prelude::*;
use std::time::Duration;
use std::{borrow::Cow, rc::Rc};

use rune::ScrollSpec;

use crate::icons::{ICON_CHECK, ICON_COPY};
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::Dialog;

const COPIED_FEEDBACK_MS: u64 = 1500;
const ROOT_KEY: &str = "filter-sql-preview-dialog";
const PRE_MAX_HEIGHT: f32 = 192.0;
const BODY_MAX_HEIGHT: f32 = 360.0;
const LOADING_PAD_Y: f32 = 32.0;

pub use datazen_ui_api::{
    NativeAppliedTablePlan as TableReadPreviewSql, NativeTablePlanCount as CountStrategy,
};

type Close<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type CopyGuard<S> = Rc<dyn Fn(&S) -> bool>;
type Copied<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

struct Statement<'a> {
    key: &'static str,
    label: Cow<'static, str>,
    sql: &'a str,
}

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
        pub preview: Option<&'a TableReadPreviewSql>;
        pub error: Option<&'a str>;
        pub copied: bool;
    }

    crate::ui::tx_callbacks! {
        on_close()
        pub(crate) on_close_tx;
    }

    pub fn on_copy_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    pub(crate) fn copy_guard(mut self, guard: impl Fn(&S) -> bool + 'static) -> Self {
        self.copy_guard = Some(Rc::new(guard));
        self
    }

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
