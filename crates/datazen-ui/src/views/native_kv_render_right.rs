//! Redis key detail pane and database navigation tabs.
use super::super::EditMode;
use super::tools;
use super::{
    close_database_actions, control, database_action, AppState, KvWorkbench, TextField, DB_ACTIONS,
};
use rune::{
    col, row, text,
    tok::{self, type_},
    El,
};

pub(super) fn tabs(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut tabs = row()
        .h_full()
        .min_w(0.0)
        .grow(1.0)
        .key("native-kv-right-tab-list")
        .role("tablist")
        .focus_group();
    for (key, label, name, section) in [
        ("native-kv-tab-details", "Items", "Key details", Some(None)),
        (
            "native-kv-tab-console",
            "Console",
            "Console",
            Some(Some(tools::Section::Console)),
        ),
        (
            "native-kv-tab-pubsub",
            "Pub/Sub",
            "Pub/Sub",
            Some(Some(tools::Section::PubSub)),
        ),
        ("native-kv-tab-slowlog", "Slow log", "Slow log", None),
    ] {
        let selected = match section {
            None => state.slowlog_visible,
            Some(None) => !state.tools.open && !state.slowlog_visible,
            Some(Some(section)) => state.tools.open && state.tools.section == section,
        };
        let choose = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(section) = section {
                s.kv_show_tools(section);
            } else {
                s.kv_show_slowlog();
            }
        };
        let tab = row()
            .key(key)
            .role("tab")
            .label(name)
            .help(name)
            .focusable(true)
            .focus_selected(selected)
            .h(40.0)
            .min_w(0.0)
            .grow(1.0)
            .px(2.0)
            .center()
            .hover(kit.c.surface_raised)
            .focus_ring(2.0, 0.0, kit.c.border_focus)
            .child(
                text(label)
                    .font(type_::LABEL)
                    .min_w(0.0)
                    .truncate()
                    .color(if selected {
                        theme.text
                    } else {
                        theme.text_secondary
                    }),
            )
            .children(selected.then(|| {
                row()
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(2.0)
                    .fill(kit.c.bg_accent)
                    .a11y_hidden()
            }))
            .on_press_tx(choose);
        tabs = tabs.child(crate::ui::dialog::focused_enter(
            tab,
            key.to_owned(),
            choose,
        ));
    }
    let context = format!(
        "DB {}{}",
        state.db_index.unwrap_or(0),
        if state.writable { "" } else { " · Read only" }
    );
    let disclosure_label = format!(
        "DB {}{} {}",
        state.db_index.unwrap_or(0),
        if state.writable { "" } else { " · RO" },
        if state.db_picker_open { "▴" } else { "▾" }
    );
    let disclosure = database_action(DB_ACTIONS, &disclosure_label, theme, |s, tx| {
        if let Some(vm) = s.native_kv.as_mut() {
            if vm.db_picker_open {
                close_database_actions(s, tx);
            } else {
                vm.db_picker_open = true;
                tx.focus("native-kv-db-prev", tx.by_keys());
            }
        }
    })
    .focus_selected(state.db_picker_open)
    .label(format!(
        "{context}, {} database actions",
        if state.db_picker_open { "hide" } else { "show" }
    ))
    .help(format!("{context} · Database actions"));
    row()
        .key("native-kv-section-tabs")
        .w_full()
        .min_w(0.0)
        .h(40.0)
        .shrink()
        .center_y()
        .gap(4.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(tabs)
        .child(disclosure)
}

pub(super) fn detail(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut header = col()
        .key("native-kv-detail-toolbar")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .px(12.0)
        .py(8.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base);
    if let Some(key) = &state.selected {
        let title = text(key.clone())
            .key("native-kv-selected")
            .font(type_::TITLE)
            .color(kit.c.text_base)
            .min_w(0.0)
            .grow(1.0)
            .truncate()
            .help(key.clone());
        let mut selection = row()
            .key("native-kv-selected-actions")
            .w_full()
            .min_w(0.0)
            .center_y()
            .gap(6.0)
            .child(title);
        if state.lease_confirmed
            && state.detail_request.is_none()
            && state.edit_request.is_none()
            && state.draft.is_none()
        {
            let (connection, generation) = state.tab_owner();
            let connection = connection.to_owned();
            let db = state.pane.db_index;
            let view_epoch = state.tool_view_epoch;
            let key = key.clone();
            selection = selection.child(
                control("native-kv-detail-refresh", "Refresh value", theme).on_press(
                    move |s: &mut AppState| {
                        if s.active == crate::types::Section::Workspace
                            && s.desktop_connection.as_deref() == Some(connection.as_str())
                            && s.native_kv.as_ref().is_some_and(|vm| {
                                vm.lease_confirmed
                                    && vm.tab_owner() == (connection.as_str(), generation)
                                    && vm.pane.db_index == db
                                    && vm.tool_view_epoch == view_epoch
                                    && vm.selected.as_deref() == Some(key.as_str())
                                    && vm.detail_request.is_none()
                                    && vm.edit_request.is_none()
                                    && vm.draft.is_none()
                            })
                        {
                            s.kv_select(key.clone());
                        }
                    },
                ),
            );
        }
        header = header.child(selection);
    } else {
        header = header.child(
            text("Key details")
                .font(type_::LABEL)
                .color(kit.c.text_base),
        );
    }
    let mut body = col()
        .key("native-kv-detail-content")
        .w_full()
        .gap(8.0)
        .padding(12.0);
    // ScrollXY deliberately gives its child unrestricted intrinsic width.
    // String mode wraps within the actual pane; other typed detail grids
    // retain their existing horizontal scrolling.
    if state
        .detail
        .as_ref()
        .is_some_and(|value| value.key_type.eq_ignore_ascii_case("string"))
    {
        let viewport = rune::memo::layout_size("native-kv-detail-scroll")
            .map(|[width, _]| width)
            .filter(|width| width.is_finite() && *width > 0.0);
        if let Some(width) = viewport {
            body = body.w(width).min_w(0.0);
        }
    }
    if state.detail_request.is_some() {
        body = body.child(
            text("Loading value…")
                .key("native-kv-detail-loading")
                .color(kit.c.text_muted),
        );
    } else if let Some(error) = &state.detail_error {
        body = body.child(
            text(error.clone())
                .key("native-kv-detail-error")
                .w_full()
                .color(kit.c.text_base)
                .wrap(),
        );
    } else if let Some(value) = &state.detail {
        header = header.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(
                    text(value.key_type.clone())
                        .key("native-kv-type")
                        .color(kit.c.text_muted),
                )
                .child(
                    text(super::ttl(value.ttl))
                        .key("native-kv-ttl")
                        .color(kit.c.text_muted),
                ),
        );
        body = if value.key_type.eq_ignore_ascii_case("string") {
            body.child(super::super::hex::view(state, value, theme, dark))
        } else if let Some(preview) = &value.collection_preview {
            if matches!(
                preview,
                datazen_ui_api::native_kv::KvCollectionPreview::List(_)
            ) {
                body.child(super::super::list_page::view(
                    state,
                    preview,
                    value.list_has_next,
                    theme,
                    dark,
                ))
            } else if matches!(
                preview,
                datazen_ui_api::native_kv::KvCollectionPreview::Stream(_)
            ) {
                body.child(super::super::stream_groups::view(
                    state, preview, theme, dark,
                ))
            } else if matches!(
                preview,
                datazen_ui_api::native_kv::KvCollectionPreview::Hash { .. }
            ) {
                body.child(super::super::hash_scan::view(state, preview, theme, dark))
            } else {
                body.child(super::super::set_scan::view(state, preview, theme, dark))
            }
        } else {
            body.child(
                text(value.preview.clone())
                    .key("native-kv-value")
                    .color(theme.text),
            )
        };
    } else {
        body = body.child(
            text("Select a key to preview its value.")
                .w_full()
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    if let Some(message) = &state.edit_notice {
        body = body.child(
            text(message.clone())
                .key("native-kv-edit-notice")
                .w_full()
                .wrap(),
        );
    }
    if state.writable
        && !state.pane.list_pager.browse_only()
        && !state.pane.member_scan.browsing
        && !state.pane.hash_scan.browsing
    {
        body = body.child(edit_panel(state, theme, dark));
    }
    col()
        .key("native-kv-detail")
        .w_full()
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(header)
        .child(
            col()
                .key("native-kv-detail-scroll")
                .w_full()
                .min_w(0.0)
                .min_h(0.0)
                .grow(1.0)
                .scroll_xy()
                .child(body),
        )
}

fn edit_panel(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    if let Some(draft) = &state.draft {
        let mut panel = col().key("native-kv-editor").w_full().gap(5.0);
        if state.edit_request.is_some() {
            return panel.child(text("Saving to Redis…").key("native-kv-edit-loading"));
        }
        let label = match &draft.mode {
            EditMode::String => "String value".to_owned(),
            EditMode::Hash(field) => format!("Hash field: {field}"),
            EditMode::Ttl(_) => "TTL in seconds (-1 removes expiry)".to_owned(),
            EditMode::Collection(_, label) => label.clone(),
        };
        panel = panel
            .child(text(label.clone()).key("native-kv-edit-label"))
            .child(
                TextField::new("native-kv-edit-input", &draft.value)
                    .height(28.0)
                    .width(320.0)
                    .label(label.clone())
                    .on_edit(|s: &mut AppState| s.native_kv_edit_input())
                    .build(dark),
            );
        return panel.child(
            row()
                .gap(6.0)
                .child(control("native-kv-save", "Save", theme).on_press(AppState::kv_save))
                .child(
                    control("native-kv-discard", "Discard draft", theme)
                        .on_press(AppState::kv_discard),
                ),
        );
    }
    let Some(value) = &state.detail else {
        return col();
    };
    if value.ttl == -2 {
        return col();
    }
    // The detail body scrolls horizontally; flex-wrap needs the viewport
    // width rather than the scroll content's unbounded intrinsic width.
    let width = rune::memo::layout_with("native-kv-detail", |rect| rect[2].floor())
        .filter(|width| *width > 0.0)
        .map_or(240.0, |width| (width - 24.0).max(1.0));
    let mut buttons = row()
        .key("native-kv-edit-actions")
        .w(width)
        .max_w(width)
        .min_w(0.0)
        .gap(6.0)
        .flex_wrap();
    let key_type = value.key_type.clone();
    let ttl = value.ttl.to_string();
    buttons = buttons.child(control("native-kv-edit-ttl", "Change TTL", theme).on_press(
        move |s: &mut AppState| {
            s.kv_begin_edit(EditMode::Ttl(key_type.clone()), ttl.clone());
        },
    ));
    if let Some(original) = &value.string_edit {
        let original = original.clone();
        buttons = buttons.child(
            control("native-kv-edit-string", "Edit String", theme).on_press(
                move |s: &mut AppState| {
                    s.kv_begin_edit(EditMode::String, original.clone());
                },
            ),
        );
    }
    for (index, (field, original)) in value.hash_fields.iter().cloned().enumerate() {
        buttons = buttons.child(
            control(
                &format!("native-kv-edit-hash-{index}"),
                &format!("Edit {field}"),
                theme,
            )
            .on_press(move |s: &mut AppState| {
                s.kv_begin_edit(EditMode::Hash(field.clone()), original.clone());
            }),
        );
    }
    for (index, (label, target, original)) in value.collection_edits.iter().cloned().enumerate() {
        buttons = buttons.child(
            control(&format!("native-kv-edit-collection-{index}"), &label, theme).on_press(
                move |s: &mut AppState| {
                    s.kv_begin_edit(
                        EditMode::Collection(target.clone(), label.clone()),
                        original.clone(),
                    )
                },
            ),
        );
    }
    buttons
}
