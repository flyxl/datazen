//! Read-only DDL for the typed object tab and object overview. Table DDL has
//! its own genuine structure-read owner in `table`.
use crate::icons::ICON_COPY;
use crate::ui::prelude::*;
use std::{rc::Rc, time::Duration};

pub(crate) mod table;

/// The worker supplies the definition or an error comment. One immutable
/// string is retained by the actual object owner and shared with its Copy
/// callback; only Rune's text paint and the explicit clipboard action need
/// an owned string. No second state machine or empty identity is assembled.
pub(crate) fn definition_text(result: Result<String, String>) -> Rc<String> {
    Rc::new(result.unwrap_or_else(|error| format!("-- {error}")))
}

pub fn object_snapshot<S: 'static>(ddl: &Rc<String>, dark: bool) -> El {
    let k = kit(dark);
    let mut copy = button::small(t("common.copy"), ButtonVariant::Ghost)
        .icon(&ICON_COPY)
        .build_keyed(k, "db-object-ddl-copy");
    if !ddl.is_empty() {
        let ddl = Rc::clone(ddl);
        copy = copy.on_press(move |_: &mut S, tx: &mut Tx| {
            tx.copy(ddl.as_str().to_owned());
            tx.wake_after(Duration::from_millis(2000));
        });
    }
    layout::full_column("db-object-ddl")
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(
            layout::flexible_aligned_row("db-object-ddl-header", 8.0)
                .child(
                    crate::ui::typography::secondary(k, "DDL")
                        .key("db-object-ddl-title")
                        .wrap(),
                )
                .child(row().flex_width())
                .child(copy),
        )
        .child(
            layout::pane("db-object-ddl-code").min_w(0.0).child(
                k.base_text(ddl.as_str(), crate::sql_editor::editor_font())
                    .key("db-object-ddl-ddl")
                    .selectable(true)
                    .fit_width()
                    .wrap_anywhere(),
            ),
        )
}
