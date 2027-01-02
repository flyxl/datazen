
use crate::ui::prelude::*;

const PAD_X: f32 = 24.0;
const PAD_Y: f32 = 12.0;
const GAP: f32 = 12.0;

pub fn workflow_editor_action_bar<S: 'static>(
    save_key: impl Into<String>,
    save_disabled: bool,
    on_save: impl Fn(&mut S) + 'static,
    on_cancel: impl Fn(&mut S) + 'static,
    dark: bool,
) -> El {
    let k = kit(dark);
    let cancel = button::extra_large(t("common.cancel").to_owned(), ButtonVariant::Outline)
        .on_press(move |state: &mut S| on_cancel(state))
        .build_keyed(k, "workflow-editor-cancel");
    let save = button::extra_large(t("common.save").to_owned(), ButtonVariant::Contrast)
        .disabled(save_disabled)
        .on_press(move |state: &mut S| on_save(state))
        .build_keyed(k, save_key.into());
    crate::ui::layout::full_column("workflow-editor-action-bar")
        .shrink()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .fill(k.c.bg_base)
        .px(PAD_X)
        .py(PAD_Y)
        .child(
            crate::ui::layout::full_row("workflow-editor-action-bar-row")
                .shrink()
                .gap(GAP)
                .center_y()
                .justify_end()
                .child(cancel)
                .child(save),
        )
}
