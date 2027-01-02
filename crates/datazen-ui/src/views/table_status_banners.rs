
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::ui::bind_action as emit;
use crate::ui::copyable::CopyableError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableStatusBannersVm {
    pub error: Option<String>,
    pub has_work: bool,
    pub insert_notice: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableStatusBannersAction {
    Retry,
}

type ActionFn<S> = Rc<dyn Fn(&mut S, TableStatusBannersAction) + 'static>;

pub fn build<S: 'static>(
    vm: &TableStatusBannersVm,
    on_action: Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut column = crate::ui::layout::flexible_column("table-status-banners");
    let has_error = vm.error.as_deref().is_some_and(|error| !error.is_empty());

    if has_error {
        let message = vm.error.clone().unwrap_or_default();
        let retry = button::small(t("common.retry"), ButtonVariant::Ghost)
            .on_press(emit(&on_action, TableStatusBannersAction::Retry))
            .build_keyed(k, "table-status-retry");
        column = column.child(
            crate::ui::layout::aligned_row("table-status-error", 12.0)
                .flex_wrap()
                .px(12.0)
                .py(8.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.danger.border)
                .child(
                    CopyableError::new("table-status-error-copy", message)
                        .copy_button(true)
                        .build::<S>(k)
                        .flex_width(),
                )
                .child(retry),
        );
        if vm.has_work {
            column = column.child(
                crate::ui::layout::full_row("table-status-pending-hint")
                    .px(12.0)
                    .py(6.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.warning.border)
                    .child(text(t("tableData.errorPendingHint")).color(k.c.warning.fg)),
            );
        }
    }

    if let Some(notice) = vm
        .insert_notice
        .as_deref()
        .filter(|notice| !notice.is_empty())
    {
        column = column.child(
            row()
                .key("table-insert-degraded")
                .role("status")
                .fit_width()
                .px(12.0)
                .py(6.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .child(
                    text(notice.to_owned())
                        .fit_width()
                        .color(k.c.text_muted)
                        .wrap_anywhere(),
                ),
        );
    }
    column
}
