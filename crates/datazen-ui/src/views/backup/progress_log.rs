
use crate::ui::prelude::*;
use std::borrow::Cow;
use std::rc::Rc;

use rune::{GrowthSpec, ScrollSpec};

use super::progress_log_state::ROW_HEIGHT;
use crate::icons::ICON_COPY;

pub struct ProgressLog<'a, S: 'static> {
    lines: &'a [String],
    copied: bool,
    auto_scroll: bool,
    on_copy: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
}

impl<'a, S: 'static> ProgressLog<'a, S> {
    pub fn new(lines: &'a [String]) -> Self {
        Self {
            lines,
            copied: false,
            auto_scroll: true,
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub copied: bool;
        pub auto_scroll: bool;
    }

    crate::ui::callbacks! {
        on_copy(&mut S, &mut Tx);
    }

    pub fn build(self, k: &Kit) -> El {
        if self.lines.is_empty() {
            return col().key("backup-progress-log-spacer").flex_height();
        }
        let copy = self
            .on_copy
            .unwrap_or_else(|| Rc::new(|_: &mut S, _: &mut Tx| {}));
        let label = if self.copied {
            t("backup.logCopied")
        } else {
            t("backup.copyLog")
        };
        let lines = self.lines.to_vec();
        let count = lines.len();
        let row_h = ROW_HEIGHT as f32;
        let ink = k.c.text_muted;
        let rows = layout::full_column("backup-progress-log-rows")
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                row_h,
                |_state: &S, index| Cow::Owned(format!("backup-progress-log-line-{index}")),
                move |_state: &S, index| {
                    let line = lines.get(index).cloned().unwrap_or_default();
                    styled_text(line, TextStyle::new(11.0, 400.0).mono().lh(row_h), ink)
                        .h(row_h)
                        .truncate()
                },
            );
        layout::pane("backup-progress-log-wrap")
            .mb(12.0)
            .child(
                layout::full_row("backup-progress-log-header")
                    .mb(4.0)
                    .center_y()
                    .child(
                        k.faint_text(t("backup.progressLog").to_owned(), k.ty.small_medium)
                            .flex_width(),
                    )
                    .child(
                        row()
                            .key("backup-progress-log-copy")
                            .px(6.0)
                            .py(2.0)
                            .gap(4.0)
                            .center_y()
                            .radius(crate::ui::BUTTON_RADIUS)
                            .hover(k.c.hover)
                            .on_press(move |state: &mut S, tx: &mut Tx| copy(state, tx))
                            .child(icon(&ICON_COPY, 12.0).color(k.c.text_faint))
                            .child(k.faint_text(label.to_owned(), k.ty.small)),
                    ),
            )
            .child(
                layout::pane("backup-progress-log")
                    .px(8.0)
                    .py(4.0)
                    .framed(k, 6.0, k.c.layer_01)
                    .scroll(ScrollSpec {
                        stick_bottom: self.auto_scroll,
                    })
                    .child(rows),
            )
    }
}
