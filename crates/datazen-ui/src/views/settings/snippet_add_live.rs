use crate::ui::field::FieldFrame;
use crate::ui::prelude::*;
use rune::text_input;
use rune_kit::Placement;
use std::sync::Arc;

use crate::icons::{ICON_CODE_2, ICON_PENCIL, ICON_PLUS, ICON_TRASH};
use crate::state_def::AppState;
use crate::ui::{
    dialog::{on_activate, Dialog},
    field::TextField,
    kit::kit,
    tooltip::Tooltip,
};

const TEMPLATE_MIN_HEIGHT: f32 = 118.0;
const TEMPLATE_MAX_HEIGHT: f32 = 320.0;
const CAPTION: TextStyle = crate::ui::typography::SMALL;

pub(in crate::views) fn section(state: &AppState, k: &Kit) -> El {
    let add = t("query.snippets.add");
    let inventory = state.native_editor_snippets();
    let inventory_ready = state.native_snippet_inventory_ready();
    let library = state.library_snippets();
    let saved: Vec<_> = inventory
        .iter()
        .enumerate()
        .filter(|(_, snippet)| !library || state.library_matches(&snippet.name, &snippet.sql))
        .map(|(index, _)| index)
        .collect();
    let busy = state.native_snippets_busy();
    let epoch = state.query.native_snippet_add.epoch;
    let refresh = t("settings.nativeSnippet.refresh");
    let mut actions = row().gap(8.0).center_y();
    if state.native_snippet_list_recovery() {
        let refresh_button =
            button(k, "snippet-refresh", refresh, false).child(k.muted_text(refresh, CAPTION));
        actions = actions.child(if busy {
            refresh_button.disabled(true)
        } else {
            refresh_button.on_press(move |s: &mut AppState| s.refresh_native_snippets(epoch, false))
        });
    }
    let add_button = button(k, "snippet-add", add, true)
        .child(icon(&ICON_PLUS, 14.0).color(k.c.submit_fg))
        .child(text(add).font(CAPTION).color(k.c.submit_fg));
    actions = actions.child(if busy || !inventory_ready {
        add_button.disabled(true)
    } else {
        let open = move |s: &mut AppState, _: &mut rune::Tx| {
            if s.query.native_snippet_add.epoch == epoch {
                s.open_native_snippet_add();
            }
        };
        on_activate(add_button, "snippet-add".to_owned(), open)
    });
    let custom = t("query.snippets.custom");
    let caption = TextStyle::new(11.0, 500.0).lh(16.5).tracking(0.55);
    let mut card = layout::full_column("settings-snippets")
        .padding(15.0)
        .gap(16.0)
        .framed(k, k.radius.lg, k.c.surface_weak)
        .child(
            layout::aligned_row("settings-snippets-header", 8.0)
                .justify_between()
                .flex_wrap()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(icon(&ICON_CODE_2, 16.0).color(k.c.text_accent))
                        .child(
                            k.base_text(
                                t("query.snippets").to_uppercase(),
                                crate::ui::typography::SMALL_SEMIBOLD.tracking(0.6),
                            )
                            .key("settings-snippets-heading"),
                        ),
                )
                .child(actions),
        );
    let mut group = layout::stack("settings-snippets-custom", 8.0).child(
        k.faint_text(
            if inventory_ready {
                format!("{} ({})", custom.to_uppercase(), saved.len())
            } else {
                custom.to_uppercase()
            },
            caption,
        )
        .key("settings-snippets-custom-heading"),
    );
    if !inventory_ready {
        group = group.child(
            k.faint_text(
                t(if busy {
                    "common.loading"
                } else {
                    "settings.nativeSnippet.remoteUnavailable"
                }),
                CAPTION,
            )
            .key("settings-snippets-unconfirmed")
            .wrap(),
        );
    } else if saved.is_empty() {
        group = group.child(
            layout::full_column("settings-snippets-empty")
                .padding(16.0)
                .items_center()
                .outlined(k, k.radius.sm)
                .child(
                    k.faint_text(
                        t(
                            if state.library_snippets() && !state.library_search().trim().is_empty()
                            {
                                "hub.noMatches"
                            } else {
                                "query.snippets.emptyCustom"
                            },
                        ),
                        CAPTION,
                    )
                    .wrap(),
                ),
        );
    } else {
        let mut list = layout::full_column("settings-snippets-custom-list").framed(
            k,
            k.radius.sm,
            k.c.surface_base,
        );
        for (index, original) in saved.into_iter().enumerate() {
            list.push_if(index != 0, || col().w_full().h(1.0).fill(k.c.border_base));
            let snippet = &inventory[original];
            let edit = t("query.snippets.edit");
            let delete = t("common.delete");
            let summary = snippet.sql.replace('\n', " ");
            let edit_button = button(k, &format!("snippet-edit-{index}"), edit, false)
                .w(28.0)
                .px(0.0)
                .help(edit)
                .child(icon(&ICON_PENCIL, 14.0).color(k.c.text_muted));
            let edit_button = if busy {
                edit_button.disabled(true)
            } else {
                let selected = Arc::clone(&inventory);
                let open = move |s: &mut AppState, _: &mut rune::Tx| {
                    if s.query.native_snippet_add.epoch == epoch {
                        s.open_native_snippet_edit(&selected[original]);
                    }
                };
                on_activate(edit_button, format!("snippet-edit-{index}"), open)
            };
            let delete_button = button(k, &format!("snippet-delete-{index}"), delete, false)
                .w(28.0)
                .px(0.0)
                .help(delete)
                .child(icon(&ICON_TRASH, 14.0).color(k.c.danger.fg));
            let delete_button = if busy {
                delete_button.disabled(true)
            } else {
                let selected = Arc::clone(&inventory);
                delete_button.on_press(move |s: &mut AppState| {
                    if s.query.native_snippet_add.epoch == epoch {
                        s.request_snippet_delete(&selected[original]);
                    }
                })
            };
            let description = snippet.metadata.as_ref().map(|m| {
                k.muted_text(m.description.clone(), caption)
                    .key(format!("snippet-description-{index}"))
                    .fit_width()
                    .truncate()
            });
            let mut content = col().flex_width().gap(2.0).child(
                row()
                    .gap(6.0)
                    .center_y()
                    .min_w(0.0)
                    .child(
                        k.base_text(snippet.name.clone(), CAPTION.mono())
                            .min_w(0.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(
                        row()
                            .radius(k.radius.sm)
                            .px(6.0)
                            .fill(k.alpha(k.c.bg_accent, 0.12))
                            .child(k.accent_text(custom, TextStyle::new(10.0, 500.0).lh(15.0))),
                    ),
            );
            content.extend_children(description);
            content = content.child(
                k.faint_text(summary, caption.mono())
                    .key(format!("snippet-summary-{index}"))
                    .fit_width()
                    .truncate(),
            );
            if library
                && state
                    .query_editor_viewport()
                    .is_some_and(|v| v.owns_current_query(state))
            {
                let selected = Arc::clone(&inventory);
                let key = format!("snippet-insert-{index}");
                let insert = move |s: &mut AppState, tx: &mut rune::Tx| {
                    if s.library_snippets()
                        && s.remote_snippet_row_current(&selected[original])
                        && s.insert_in_query(&selected[original].sql)
                    {
                        tx.focus(crate::sql_editor::QUERY_EDITOR, false);
                    }
                };
                content = on_activate(
                    content
                        .key(key.clone())
                        .role("button")
                        .focusable(true)
                        .label(snippet.name.clone()),
                    key,
                    insert,
                );
            }
            list = list.child(
                layout::full_row(format!("snippet-row-{index}"))
                    .px(11.0)
                    .py(10.0)
                    .gap(12.0)
                    .center_y()
                    .justify_between()
                    .hover(k.c.surface_hover)
                    .child(content)
                    .child(
                        row()
                            .gap(4.0)
                            .min_w(60.0)
                            .center_y()
                            .child(edit_button)
                            .child(delete_button),
                    ),
            );
        }
        group = group.child(list);
    }
    card = card.child(group);
    card.push_if(busy, || {
        k.muted_text(t("common.loading"), CAPTION)
            .key("snippet-list-pending")
            .role("status")
    });
    card.push_some(state.query.snippet_error.as_ref(), |error| {
        k.error_text(error.clone(), CAPTION)
            .key("snippet-error")
            .w_full()
            .wrap()
    });
    card
}

pub(in crate::views) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let draft = &state.query.native_snippet_add;
    if !state.on_editor_settings() || !draft.open {
        return;
    }
    let epoch = draft.epoch;
    let busy = state.native_snippets_busy();
    let writing = state.native_snippet_write_pending();
    let k = kit(dark);
    let mut panel = k.clone();
    panel.c.bg_base = k.c.surface_weak;
    let owned = state.supports_async_snippets();
    let name = if owned {
        t("query.snippets.prefix")
    } else {
        t("settings.nativeSnippet.name")
    };
    let sql = t("query.snippets.template");
    let field = |label: &str, editor: El, help: Option<El>| {
        let label_row = row()
            .gap(4.0)
            .center_y()
            .child(k.muted_text(label.to_owned(), CAPTION))
            .child(k.error_text("*", CAPTION))
            .children(help);
        col()
            .w_full()
            .gap(6.0)
            .child(label_row)
            .child(editor.focus_within_ring(1.0, -1.0, k.c.border_focus))
    };
    let mut hints = Vec::new();
    let prefix_help = owned.then(|| {
        snippet_help(
            state,
            k,
            epoch,
            "snippet-prefix-help",
            name,
            t("query.snippets.prefixHint").to_owned(),
            &mut hints,
        )
    });
    let template_help = owned.then(|| {
        snippet_help(
            state,
            k,
            epoch,
            "snippet-template-help",
            sql,
            format!(
                "{}\n{}",
                t("query.snippets.syntaxGuideTitle"),
                t("query.snippets.syntaxGuide")
            ),
            &mut hints,
        )
    });
    let mut body = col().gap(16.0).w_full();
    if owned {
        body = body.pt(10.0).pb(8.0);
    }
    if let Some(error) = &draft.error {
        body = body.child(
            layout::full_column("snippet-add-error-box")
                .padding(8.0)
                .radius(6.0)
                .fill(k.c.danger.fg.alpha(0.15))
                .child(
                    k.error_text(error.clone(), CAPTION)
                        .key("snippet-add-error")
                        .role("status")
                        .w_full()
                        .wrap(),
                ),
        );
    }
    body.push_if(busy, || {
        k.muted_text(t("common.loading"), CAPTION)
            .key("snippet-draft-pending")
            .role("status")
    });
    let name_field = if !owned && draft.edit_target.is_some() {
        col()
            .w_full()
            .gap(6.0)
            .child(k.muted_text(name, CAPTION))
            .child(
                k.base_text(draft.name.text.clone(), crate::ui::typography::BODY.mono())
                    .key("snippet-edit-identity")
                    .w_full()
                    .wrap(),
            )
    } else {
        field(
            name,
            TextField::standard("snippet-name-input", &draft.name)
                .height(36.0)
                .label(name)
                .placeholder(if owned {
                    t("query.snippets.prefixPlaceholder")
                } else {
                    name
                })
                .pad_x(12.0)
                .text_style(crate::ui::typography::BODY)
                .disabled(writing)
                .on_edit(|s: &mut AppState| &mut s.query.native_snippet_add.name)
                .on_change(move |s: &mut AppState, _| clear_form_error(s, epoch))
                .build(dark),
            prefix_help,
        )
    };
    let height = if owned {
        draft.template_height.unwrap_or(TEMPLATE_MIN_HEIGHT)
    } else {
        TEMPLATE_MIN_HEIGHT
    };
    let input = text_input(&draft.sql, CAPTION.mono())
        .key("snippet-sql-input")
        .label(sql)
        .w_full()
        .h(height)
        .px(12.0)
        .py(8.0)
        .field_frame(k, draft.sql.focused)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection());
    let input = if owned {
        input.placeholder(t("query.snippets.templatePlaceholder"), k.c.text_faint)
    } else {
        input
    };
    let input = if writing {
        input.disabled(true)
    } else {
        input
            .on_edit(|s: &mut AppState| &mut s.query.native_snippet_add.sql)
            .on_input_change(move |s: &mut AppState, _| clear_form_error(s, epoch))
            .on_submit(move |s: &mut AppState, _| {
                if s.on_editor_settings()
                    && s.query.native_snippet_add.open
                    && s.query.native_snippet_add.epoch == epoch
                    && !s.native_snippet_write_pending()
                {
                    s.query.native_snippet_add.sql.insert("\n");
                }
            })
    };
    body = body.child(name_field);
    if owned {
        let description = t("query.snippets.description");
        body = body.child(
            col()
                .w_full()
                .gap(6.0)
                .child(k.muted_text(description, CAPTION))
                .child(
                    TextField::standard("snippet-description-input", &draft.description)
                        .height(36.0)
                        .label(description)
                        .placeholder(t("query.snippets.descriptionPlaceholder"))
                        .pad_x(12.0)
                        .text_style(crate::ui::typography::BODY)
                        .disabled(writing)
                        .on_edit(|s: &mut AppState| &mut s.query.native_snippet_add.description)
                        .on_change(move |s: &mut AppState, _| clear_form_error(s, epoch))
                        .build(dark)
                        .focus_within_ring(1.0, -1.0, k.c.border_focus),
                ),
        );
    }
    let input = if owned {
        layout::flexible_column("snippet-template-resizable")
            .child(input)
            .child(template_resize_grip(epoch, height, writing, k))
    } else {
        input
    };
    body = body.child(field(sql, input, template_help));

    let cancel = t("common.cancel");
    let save = t("common.save");
    let title = if draft.edit_target.is_some() {
        t("query.snippets.edit")
    } else {
        t("query.snippets.add")
    };
    let cancel_button =
        button(k, "snippet-cancel", cancel, false).child(k.muted_text(cancel, CAPTION));
    let cancel_button = if owned {
        cancel_button.h(36.0).px(18.0)
    } else {
        cancel_button
    };
    let close = move |s: &mut AppState, _: &mut rune::Tx| s.close_native_snippet_add(epoch);
    let cancel_button = if writing {
        cancel_button.disabled(true)
    } else {
        on_activate(cancel_button, "snippet-cancel".to_owned(), close)
    };
    let save_button =
        button(k, "snippet-save", save, true).child(text(save).font(CAPTION).color(k.c.submit_fg));
    let save_button = if owned {
        save_button.h(36.0).px(18.0)
    } else {
        save_button
    };
    let save_button = if busy || !state.native_snippet_inventory_ready() {
        save_button.disabled(true)
    } else {
        let submit = move |s: &mut AppState, _: &mut rune::Tx| s.submit_native_snippet_add(epoch);
        on_activate(save_button, "snippet-save".to_owned(), submit)
    };
    let mut dialog = Dialog::new("snippet-edit-dialog", title)
        .open_at(epoch)
        .width(576.0)
        .fit_body(420.0)
        .header_pad((21.0, 17.5))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .child(body);
    if owned {
        dialog = dialog.footer_height(61.0);
    }
    if !writing {
        dialog = dialog.on_close_tx_with_focused_enter(close);
    }
    if state.supports_async_snippets() && draft.may_refresh_after_error {
        let label = t("settings.nativeSnippet.refresh");
        let refresh_button =
            button(k, "snippet-draft-refresh", label, false).child(k.muted_text(label, CAPTION));
        dialog = dialog.footer(if busy {
            refresh_button.disabled(true)
        } else {
            refresh_button.on_press(move |s: &mut AppState| s.refresh_native_snippets(epoch, true))
        });
    }
    dialog
        .footer(cancel_button)
        .footer(save_button)
        .build(&panel, layer);
    layer.extend(hints);
}

fn clear_form_error(state: &mut AppState, epoch: u64) {
    let draft = &mut state.query.native_snippet_add;
    if draft.open && draft.epoch == epoch && !draft.may_refresh_after_error {
        draft.error = None;
    }
}

fn template_resize_height(start: f32, dy: f32) -> f32 {
    if dy.is_finite() {
        (start + dy).clamp(TEMPLATE_MIN_HEIGHT, TEMPLATE_MAX_HEIGHT)
    } else {
        start
    }
}

fn template_resize_grip(epoch: u64, height: f32, writing: bool, k: &Kit) -> El {
    const KEY: &str = "snippet-template-resize";
    let current = move |s: &AppState| {
        s.on_editor_settings()
            && s.query.native_snippet_add.open
            && s.query.native_snippet_add.epoch == epoch
            && s.supports_async_snippets()
            && !s.native_snippet_write_pending()
    };
    let grip = row()
        .key(KEY)
        .pin(None, None, Some(2.0), Some(2.0))
        .size(18.0, 18.0)
        .role("separator")
        .label(t("settings.nativeSnippet.resizeTemplate"))
        .a11y_value(format!("{height:.0} px"))
        .center()
        .child(k.muted_text("◢", CAPTION));
    if writing {
        return grip;
    }
    grip.focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .cursor(rune::Cursor::ResizeRow)
        .on_drag(move |s: &mut AppState, drag, _| {
            if !current(s) {
                return;
            }
            let draft = &mut s.query.native_snippet_add;
            match drag.phase {
                rune::Phase::Down => {
                    drag.data = draft.template_height.unwrap_or(TEMPLATE_MIN_HEIGHT);
                }
                rune::Phase::Move => {
                    draft.template_height = Some(template_resize_height(drag.data, drag.dy));
                }
                rune::Phase::Up => {
                    let dy = if drag.cancelled() { 0.0 } else { drag.dy };
                    draft.template_height = Some(template_resize_height(drag.data, dy));
                }
            }
        })
        .on_key(move |s: &mut AppState, event, tx| {
            if !current(s) || tx.focused() != Some(KEY) || event.mods != rune::Mods::default() {
                return false;
            }
            let draft = &mut s.query.native_snippet_add;
            let start = draft.template_height.unwrap_or(TEMPLATE_MIN_HEIGHT);
            draft.template_height = Some(match event.key {
                rune::Key::Up => template_resize_height(start, -8.0),
                rune::Key::Down => template_resize_height(start, 8.0),
                rune::Key::Home => TEMPLATE_MIN_HEIGHT,
                rune::Key::End => TEMPLATE_MAX_HEIGHT,
                _ => return false,
            });
            true
        })
}

#[cfg(test)]
mod template_resize_tests {
    use super::*;

    #[test]
    fn size_is_bounded_and_nonfinite_gestures_preserve_draft() {
        assert_eq!(template_resize_height(118.0, -5.0), 118.0);
        assert_eq!(template_resize_height(118.0, 24.0), 142.0);
        assert_eq!(template_resize_height(240.0, 200.0), 320.0);
        assert_eq!(template_resize_height(192.0, f32::NAN), 192.0);
    }
}

fn snippet_help(
    state: &AppState,
    k: &Kit,
    epoch: u64,
    key: &'static str,
    label: &str,
    hint: String,
    layer: &mut Vec<El>,
) -> El {
    let current = move |s: &AppState| {
        s.on_editor_settings() && s.query.native_snippet_add.open && s.query.native_snippet_add.epoch == epoch
    };
    let toggle = move |s: &mut AppState| {
        if current(s) {
            let draft = &mut s.query.native_snippet_add;
            draft.open_help = (draft.open_help != Some(key)).then_some(key);
        }
    };
    let trigger = crate::ui::button::action(key, label)
        .size(16.0, 16.0)
        .center()
        .outlined(k, crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .child(k.muted_text("?", CAPTION))
        .on_press(toggle)
        .on_hover_change(move |s: &mut AppState, inside, tx| {
            if !current(s) {
                return;
            }
            if inside {
                s.query.native_snippet_add.open_help = Some(key);
            } else if tx.focused() != Some(key) && s.query.native_snippet_add.open_help == Some(key) {
                s.query.native_snippet_add.open_help = None;
            }
        })
        .on_key(move |s: &mut AppState, event, tx| {
            if !current(s) || tx.focused() != Some(key) || event.mods != rune::Mods::default() {
                return false;
            }
            match event.key {
                rune::Key::Enter => {
                    if !tx.key_repeat() {
                        toggle(s);
                    }
                    true
                }
                rune::Key::Escape if s.query.native_snippet_add.open_help == Some(key) => {
                    s.query.native_snippet_add.open_help = None;
                    true
                }
                _ => false,
            }
        });
    Tooltip::new(format!("{key}-tooltip"))
        .trigger(trigger)
        .label(label)
        .text(hint)
        .placement(Placement::Top)
        .open(state.query.native_snippet_add.open_help == Some(key))
        .build(k, layer)
}

fn button(k: &Kit, key: &str, label: &str, primary: bool) -> El {
    let mut button = crate::ui::button::action(key, label)
        .h(28.0)
        .px(8.0)
        .gap(4.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, k.c.border_focus);
    if primary {
        button = button.fill(k.c.bg_accent).hover(k.c.submit_hover);
    } else {
        button = button.hover(k.c.surface_hover);
    }
    button
}
