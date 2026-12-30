//! `TableStatusBanners`, ported 1:1 from
//! `packages/frontend/src/windows/connection/TableStatusBanners.tsx` (DB-06).
//!
//! The status strip above the toolbar: an error banner (copyable, with Retry),
//! the "changes are still staged" hint shown only when both an error and staged
//! work exist, and the insert-degraded notice in its own live region. Every
//! data-testid from the E2E specs is kept as a Rune key. Retry goes through an
//! injected host port — no fake IPC.
//!
//! `data_grid::view` mounts this strip for Native table pages; the Native
//! table transaction state bridge supplies its snapshot and retry action.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout::Flexible;
use std::rc::Rc;

use rune::{row, text, El};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::ui::bind_action as emit;
use crate::ui::copyable::CopyableError;
use crate::ui::kit::kit;

/// Host-owned projection of the banner props.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableStatusBannersVm {
    pub error: Option<String>,
    pub has_work: bool,
    pub insert_notice: Option<String>,
}

/// The only host intent in the React source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableStatusBannersAction {
    Retry,
}

type ActionFn<S> = Rc<dyn Fn(&mut S, TableStatusBannersAction) + 'static>;

/// Build the three conditional banners into one column (React's fragment).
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

    // React uses `insertNotice && (...)`: only the empty string is falsy.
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
