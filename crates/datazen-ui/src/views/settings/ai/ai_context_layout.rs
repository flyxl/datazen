//! Shared view helpers for the AI context settings section.

use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::typography::KitText;

/// A textarea: the raw multi-line input with React's `textarea` chrome
/// (`min-h w-full resize-y rounded border bg-surface px-2 py-1.5`). Plain
/// Return breaks the line, as a textarea does (Rune's input submits on
/// Return and breaks on Shift+Return by default, so the submit inserts the
/// newline).
pub(super) fn textarea<S: 'static>(
    key: &str,
    edit: &TextEdit,
    style: TextStyle,
    placeholder: &str,
    min_h: f32,
    access: Option<&Field<S>>,
    k: &Kit,
) -> El {
    let mut field = text_input(edit, style)
        .key(key)
        .w_full()
        .min_h(min_h)
        .px(8.0)
        .py(6.0)
        .radius(k.radius.sm)
        .border(1.0, k.c.border_base)
        .fill(k.c.bg_base)
        .placeholder(placeholder.to_owned(), k.c.text_faint)
        .caret(k.c.text_base, k.selection());
    if let Some(access) = access {
        let for_edit = Rc::clone(access);
        let for_submit = Rc::clone(access);
        field = field
            .on_edit(move |s: &mut S| for_edit(s))
            .on_submit(move |s: &mut S, _| for_submit(s).insert("\n"));
    }
    field
}

/// React's section heading: 13/600 muted, with the SettingHint "?" trigger
/// riding the existing tooltip base while settingsUi.tsx is unported.
pub(super) fn section_title(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    title: &str,
    hint: &str,
) -> El {
    let mut heading = row().key(key).min_w(0.).grow(1.).gap(4.0).center_y().child(
        k.muted_text(title.to_owned(), TextStyle::new(13.0, 600.0)
                    .family(rune::tok::Family::Named(
                        "SF Pro Display, SF Pro Text, Segoe UI, PingFang SC, Hiragino Sans GB, Microsoft YaHei, Arial, Liberation Sans, sans-serif",
                    ))
                    .lh(19.5)),
    );
    if !hint.is_empty() {
        let mark = row()
            .key(format!("{key}-mark"))
            .size(16.0, 16.0)
            .center()
            .outlined(k, 8.0)
            .child(k.muted_text("?", TEXT_11));
        heading = heading.child(
            Tooltip::new(format!("{key}-hint"))
                .trigger(mark)
                .text(hint.to_owned())
                .build(k, layer),
        );
    }
    heading
}

/// `{bytes} / {max} bytes`, muted or danger, with the over-limit hint
/// appended when `suffix_on_over` (the two page counters append it; the
/// editor's content counter does not).
pub(super) fn counter_line(
    key: &str,
    bytes: usize,
    max: usize,
    suffix_on_over: bool,
    k: &Kit,
) -> El {
    let mut label = format!("{bytes} / {max} bytes");
    if bytes > max && suffix_on_over {
        label.push_str(" · ");
        label.push_str(t("settings.ai.overLimitHint"));
    }
    text(label).key(key).font(TEXT_11).color(if bytes > max {
        k.c.danger.fg
    } else {
        k.c.text_muted
    })
}

/// One template row: name (plus the default badge) and the types · bytes
/// sub-line on the left, edit and delete icon buttons on the right.
pub(super) fn template_row<S: 'static>(
    _root: &str,
    template: &PromptTemplateVm,
    k: &Kit,
    begin_edit: &Option<IdAct<S>>,
    remove_template: &Option<IdAct<S>>,
) -> El {
    let id = template.id.clone();
    let bytes = AiContextState::template_bytes(template);

    let mut name = crate::ui::layout::control_group(format!("ai-template-row-{id}-name"), 6.0)
        .min_w(0.0)
        .child(
            k.base_text(template.name.clone(), rune::tok::type_::LABEL)
                .truncate(),
        );
    if template.is_default {
        name = name.child(
            row()
                .key(format!("ai-template-row-{id}-default"))
                .px(4.0)
                .radius(k.radius.xs)
                .fill(k.alpha(k.c.bg_accent, 0.15))
                .child(k.accent_text(t("settings.ai.defaultBadge"), TEXT_9)),
        );
    }

    let types = if template.database_types.is_empty() {
        t("settings.ai.allDatabaseTypes").to_owned()
    } else {
        template.database_types.join(", ")
    };
    let sub = row()
        .key(format!("ai-template-row-{id}-sub"))
        .gap(4.0)
        .min_w(0.0)
        .child(k.muted_text(types, TEXT_10).truncate())
        .child(k.muted_text("·", TEXT_10))
        .child(
            text(format!("{bytes} / {MAX_TEMPLATE_BYTES} bytes"))
                // React's `{bytes} / {MAX_TEMPLATE_BYTES} bytes` span: keyed so
                // the runtime row's counter is observable (the sub-line group
                // itself carries no text).
                .key(format!("ai-template-row-{id}-count"))
                .font(TEXT_10)
                .color(if bytes > MAX_TEMPLATE_BYTES {
                    k.c.danger.fg
                } else {
                    k.c.text_muted
                }),
        );

    let mut edit = IconButton::new(&ICON_PENCIL)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .label(t("common.edit"));
    if let Some(begin_edit) = begin_edit {
        let begin_edit = Rc::clone(begin_edit);
        let edit_id = id.clone();
        edit = edit.on_press(move |s: &mut S| begin_edit(s, edit_id.clone()));
    }
    let mut delete = IconButton::new(&ICON_TRASH)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .label(t("common.delete"));
    if let Some(remove_template) = remove_template {
        let remove_template = Rc::clone(remove_template);
        let delete_id = id.clone();
        delete = delete.on_press(move |s: &mut S| remove_template(s, delete_id.clone()));
    }

    crate::ui::layout::aligned_row(format!("ai-template-row-{id}"), 8.0)
        .px(8.0)
        .py(6.0)
        .radius(k.radius.sm)
        .border(1.0, k.alpha(k.c.border_base, 0.7))
        .fill(k.c.bg_base)
        .child(
            col()
                .key(format!("ai-template-row-{id}-main"))
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(name)
                .child(sub),
        )
        .child(edit.build_keyed(k, format!("ai-template-row-{id}-edit")))
        .child(delete.build_keyed(k, format!("ai-template-row-{id}-delete")))
}

/// The inline template editor: name, database types, content, byte counter,
/// the default checkbox, the rejection line and the cancel/confirm footer.
pub(super) fn editor_box<'a, S: 'static>(
    _root: &str,
    state: &AiContextState,
    editor: &TemplateEditor,
    cmp: &AiContextSettings<'a, S>,
    k: &Kit,
) -> El {
    let mut name = TextField::new("ai-template-name", &editor.name)
        .height(24.0)
        .w_full()
        .border(1.0, k.c.border_base)
        .fill(k.c.bg_base)
        .placeholder(t("settings.ai.templateNamePlaceholder"));
    if let Some(access) = &cmp.editor_name {
        let access = Rc::clone(access);
        name = name.on_edit(move |s: &mut S| access(s));
    }
    let mut types = TextField::new("ai-template-database-types", &editor.types)
        .height(24.0)
        .w_full()
        .border(1.0, k.c.border_base)
        .fill(k.c.bg_base)
        .placeholder(t("settings.ai.templateDatabaseTypesPlaceholder"));
    if let Some(access) = &cmp.editor_types {
        let access = Rc::clone(access);
        types = types.on_edit(move |s: &mut S| access(s));
    }

    let mut default = Checkbox::new("ai-context-default", editor.template.is_default)
        .label(t("settings.ai.setDefault"));
    if let Some(toggle) = &cmp.callbacks.on_toggle_default {
        let toggle = Rc::clone(toggle);
        default = default.on_toggle(move |s: &mut S| toggle(s));
    }

    let mut confirm = button::large(t("common.confirm"), ButtonVariant::Neutral);
    if let Some(apply) = &cmp.callbacks.on_apply_editor {
        let apply = Rc::clone(apply);
        confirm = confirm.on_press(move |s: &mut S| apply(s));
    }
    let mut cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
    if let Some(cancel_act) = &cmp.callbacks.on_cancel_editor {
        let cancel_act = Rc::clone(cancel_act);
        cancel = cancel.on_press(move |s: &mut S| cancel_act(s));
    }

    let mut box_el = crate::ui::layout::stack("ai-template-editor", 8.0)
        .px(8.0)
        .py(8.0)
        .outlined(k, k.radius.sm)
        .fill(k.alpha(k.c.layer_01, 0.4))
        .child(name.build(k.dark))
        .child(types.build(k.dark))
        .child(textarea(
            "ai-template-content",
            &editor.content,
            TEXT_12,
            t("settings.ai.templateContentPlaceholder"),
            100.0,
            cmp.editor_content.as_ref(),
            k,
        ))
        .child(counter_line(
            "ai-template-content-count",
            byte_len(&editor.content.text),
            MAX_TEMPLATE_BYTES,
            false,
            k,
        ))
        .child(default.build(k));
    if let Some(error) = &state.editor_error {
        box_el = box_el.child(
            k.error_text(error.message(), TEXT_11)
                .key("ai-context-editor-error"),
        );
    }
    box_el.child(
        crate::ui::layout::full_row("ai-template-editor-foot")
            .gap(6.0)
            .justify_end()
            .child(cancel.build_keyed(k, "ai-context-cancel"))
            .child(confirm.build_keyed(k, "ai-context-confirm")),
    )
}
