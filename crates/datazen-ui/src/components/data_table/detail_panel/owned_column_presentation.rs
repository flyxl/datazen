use std::rc::Rc;

use rune::{row, text, El};
use rune_kit::Kit;

use crate::i18n::t;

/// The migrated field-row action for opening the shared column display dialog.
pub(super) fn build<S: 'static>(
    k: &Kit,
    field_name: &str,
    field_raw: u32,
    on_open: &Rc<dyn Fn(&mut S, &str)>,
) -> El {
    let on_open = Rc::clone(on_open);
    let name = field_name.to_owned();
    let label = t("dataTable.columnPresentation").to_owned();
    row()
        .key(format!("detail-field-presentation-{field_name}"))
        .shrink()
        .items_center()
        .radius(crate::ui::BUTTON_RADIUS)
        .py(super::BUTTON_PAD)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover(k.c.surface_raised)
        .help(label.clone())
        .child(
            text(label)
                .key(format!("detail-field-{field_raw}-presentation-label"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        )
        .on_press(move |state: &mut S| on_open(state, &name))
}
