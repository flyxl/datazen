use std::rc::Rc;

use rune::El;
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
    crate::ui::button::hinted_action(
        format!("detail-field-presentation-{field_name}"),
        label.clone(),
    )
    .shrink()
    .items_center()
    .radius(crate::ui::BUTTON_RADIUS)
    .py(super::BUTTON_PAD)
    .focus_ring(2.0, 2.0, k.c.border_focus)
    .hover(k.c.surface_raised)
    .child(
        crate::ui::typography::caption(k, label)
            .key(format!("detail-field-{field_raw}-presentation-label")),
    )
    .on_press(move |state: &mut S| on_open(state, &name))
}
