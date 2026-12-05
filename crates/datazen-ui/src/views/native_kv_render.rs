//! Native Redis workbench layout and cached detail editor.
use super::{control, folders, tools, tree, AppState, EditMode, KvWorkbench, TextField, MAX_KEYS};
use rune::{
    col, row, text,
    tok::{self, type_},
    El,
};

fn ttl(value: i64) -> String {
    match value {
        -2 => "Key expired or missing".into(),
        -1 => "No expiry".into(),
        n if n >= 0 => format!("TTL: {n}s"),
        _ => "TTL unavailable".into(),
    }
}

fn overview(state: &KvWorkbench, theme: tok::Theme) -> El {
    let mut databases = row().w_full().gap(8.0).flex_wrap();
    for &db in &state.databases {
        databases = databases.child(
            control(
                &format!("native-kv-overview-db-{db}"),
                &format!("DB {db}"),
                theme,
            )
            .on_press_tx(move |s: &mut AppState, tx: &mut rune::Tx| {
                s.kv_choose_db(db);
                if s.native_kv.as_ref().is_some_and(|vm| !vm.overview_visible) {
                    tx.focus("native-kv-pattern", tx.by_keys());
                }
            }),
        );
    }
    let mut page = col()
        .key("native-kv-overview-page")
        .w_full()
        .h_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .color(theme.text)
        .child(text("Redis Overview").font(type_::TITLE).color(theme.text))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(
                    control("native-kv-overview-refresh", "Refresh overview", theme)
                        .on_press(AppState::kv_refresh_overview),
                )
                .child(
                    control("native-kv-disconnect", "Disconnect", theme)
                        .on_press(|s: &mut AppState| {
                            if s.kv_can_leave() {
                                s.disconnect();
                                s.active = crate::types::Section::Connections;
                            }
                        }),
                ),
        );
    if state.cluster {
        page = page.child(
            text("Cluster browsing covers one shard. Exact names search all shards.")
                .key("native-kv-cluster-scope")
                .color(theme.text)
                .wrap(),
        );
    }
    if !state.databases.is_empty() {
        page = page.child(databases);
    }
    if let Some(error) = &state.scan_error {
        page = page.child(
            text(format!("Key scan failed: {error}"))
                .key("native-kv-overview-db-error")
                .color(theme.text)
                .wrap(),
        );
    }
    if state.overview_result.as_ref().is_some_and(Result::is_err) || state.scan_error.is_some() {
        page = page.child(
            control("native-kv-overview-retry", "Retry", theme)
                .on_press_tx(|s: &mut AppState, tx: &mut rune::Tx| {
                    s.kv_refresh_overview();
                    tx.focus("native-kv-overview-refresh", tx.by_keys());
                }),
        );
    }
    let summary = match &state.overview_result {
        None => text("Loading overview…").key("native-kv-overview-loading"),
        Some(Ok(summary)) => text(summary.clone()).key("native-kv-overview-summary"),
        Some(Err(error)) => text(error.clone()).key("native-kv-overview-error"),
    };
    page.child(
        col()
            .key("native-kv-overview-scroll")
            .min_h(0.0)
            .grow(1.0)
            .w_full()
            .scroll_xy()
            .child(summary.color(theme.text)),
    )
}

pub(super) fn redis_workbench(app: &AppState, state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    if state.overview_visible {
        return overview(state, theme);
    }
    let console = state.tools.open && state.tools.section == tools::Section::Console;
    let keys = match &state.server_folders {
        Some(folder) => folders::view(folder, theme),
        None => tree::key_list(state, theme),
    };
    let (search_connection, search_session) = state.tab_owner();
    let search_connection = search_connection.to_owned();
    let search_pane = state.database_tabs()
        .find(|(_, _, selected)| *selected)
        .map(|(_, id, _)| id.to_owned());
    // The existing view generation retires on pane swap, Overview and workspace hide.
    let search_view_epoch = state.tool_view_epoch;
    let mut left = col()
        .key("native-kv-list")
        .h_full()
        .gap(4.0)
        .child(
            row().key("native-kv-search-row").w_full().min_w(0.0).center_y().gap(4.0)
                .child(
                    TextField::new("native-kv-pattern", &state.filter)
                        .height(28.0).width(if console { 150.0 } else { 190.0 })
                        .placeholder("Search keys")
                        .on_edit(|s: &mut AppState| {
                            s.native_kv
                                .as_mut()
                                .map(|vm| &mut vm.filter)
                                .unwrap_or(&mut s.native_kv_unused_input)
                        })
                        .on_key(move |s: &mut AppState, event, tx| {
                            if event.mods != rune::Mods::default()
                                || !matches!(event.key, rune::Key::Enter | rune::Key::Escape)
                                || s.active != crate::types::Section::Workspace
                                || s.desktop_connection.as_deref() != Some(search_connection.as_str())
                                || !s.native_kv.as_ref().is_some_and(|vm| {
                                    vm.tab_owner() == (search_connection.as_str(), search_session)
                                        && vm.tool_view_epoch == search_view_epoch
                                        && search_pane.as_deref().is_some_and(|pane| {
                                            vm.database_tabs()
                                                .any(|(_, id, selected)| selected && id == pane)
                                        })
                                        && vm.server_folders.is_none()
                                        && !vm.filter.is_composing()
                                })
                            {
                                return false;
                            }
                            if tx.key_repeat() {
                                return true;
                            }
                            if event.key == rune::Key::Escape {
                                // Clear both the draft and the applied pattern via the
                                // ordinary Filter action; leave type and TTL intact.
                                if s.connect_loading.is_some() || !s.kv_can_leave() {
                                    return true;
                                }
                                if let Some(vm) = &mut s.native_kv {
                                    vm.filter.clear();
                                }
                            }
                            s.kv_apply_pattern();
                            true
                        })
                        .build(dark).grow(1.0).min_w(0.0),
                )
                .child(
                    control("native-kv-pattern-apply", "Filter", theme)
                        .on_press(AppState::kv_apply_pattern),
                ),
        )
        .child(
            row().key("native-kv-filter-row").w_full().min_w(0.0).center_y().gap(4.0).flex_wrap()
                .child(
                    control("native-kv-type-filter",
                        &format!("Type: {}", state.key_type.token().unwrap_or("all")), theme)
                        .focus_selected(state.key_type.token().is_some())
                        .on_press(|s: &mut AppState| s.kv_adjust_scan(true)),
                )
                .child(
                    control("native-kv-persistent-filter",
                        if state.persistent { "No expiry only" } else { "Any TTL" }, theme)
                        .focus_selected(state.persistent)
                        .on_press(|s: &mut AppState| s.kv_adjust_scan(false)),
                )
                .child(
                    control("native-kv-tree-toggle",
                        if state.tree_mode { "Flat list" } else { "Key tree" }, theme)
                        .on_press(|s: &mut AppState| {
                            if let Some(vm) = &mut s.native_kv {
                                vm.tree_mode = !vm.tree_mode;
                            }
                        }),
                ),
        )
        .child(
            row().key("native-kv-existing-actions").w_full().min_w(0.0).center_y().gap(4.0).flex_wrap()
                .child(control("native-kv-exact", "Open exact key", theme)
                    .on_press(AppState::kv_lookup_exact_key))
                .child(control("native-kv-server-folders",
                    if state.server_folders.is_some() { "Back to scanned list" }
                    else { "Browse server folders" }, theme)
                    .on_press(AppState::kv_toggle_server_folders)),
        );
    if state.server_folders.is_none()
        && state.scan_error.is_none()
        && (state.started || !state.keys.is_empty())
    {
        left = left.child(text(format!("{} keys loaded", state.keys.len()))
            .key("native-kv-loaded").font(type_::LABEL).color(theme.text));
    }
    if state.cluster {
        left = left.child(
            text("Cluster browsing covers one shard. Exact names search all shards.")
                .key("native-kv-cluster-scope")
                .font(type_::LABEL)
                .wrap(),
        );
    }
    if state.server_folders.is_none() && state.scan_request.is_some() {
        left = left.child(text("Loading keys…").key("native-kv-scan-loading"));
    } else if state.server_folders.is_none() && state.keys.len() == MAX_KEYS {
        left = left.child(text("Key list limit reached.").key("native-kv-limit"));
    } else if state.server_folders.is_none() && (!state.started || state.cursor != 0) {
        let label = if state.scan_error.is_some() {
            "Retry key scan"
        } else {
            "Load more keys"
        };
        left = left.child(control("native-kv-more", label, theme).on_press(AppState::kv_next_page));
    } else if state.server_folders.is_none() && state.scan_error.is_none() && state.keys.is_empty() {
        let filtered = state.pattern != "*" || state.key_type.token().is_some() || state.persistent;
        let label = if filtered {
            "No matching keys."
        } else {
            "No keys found in this scan."
        };
        left = left.child(text(label).key("native-kv-empty"));
    }
    if let Some(error) = &state.scan_error {
        left = left.child(text(error.clone()).key("native-kv-scan-error").w_full().wrap());
    }
    left = left.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(keys),
    );

    let left = super::string_search::left_view(state, theme, dark, console, left);

    let detail = || right_detail(state, theme, dark);

    let nav = right_section_tabs(state, theme, dark);
    let root = col()
        .key("native-redis-workbench")
        .w_full()
        .h_full()
        .color(theme.text);
    // Keep the shared right column header outside each body scroll. The
    // Console reuses its existing bottom-pinned input and output viewport.
    let right = col()
        .key(if console { "native-kv-console-pane" } else { "native-kv-right-pane" })
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(nav)
        .children(state.db_picker_open.then(|| database_actions(state, theme, dark)))
        .child(if state.slowlog_visible {
            super::slowlog::view(&state.pane.slowlog, theme, dark, AppState::kv_refresh_slowlog)
        } else if state.tools.open { tools::view(state, theme, dark) } else { detail() });
    root.child(super::split::view(app, state, left, right, theme))
}

const DB_ACTIONS: &str = "native-kv-db-picker";

fn close_database_actions(s: &mut AppState, tx: &mut rune::Tx) {
    if let Some(vm) = s.native_kv.as_mut() {
        vm.db_picker_open = false;
        tx.focus(DB_ACTIONS, tx.by_keys());
    }
}

fn database_action(
    key: &str,
    label: &str,
    theme: tok::Theme,
    action: impl Fn(&mut AppState, &mut rune::Tx) + Copy + 'static,
) -> El {
    control(key, label, theme)
        .on_press_tx(action)
        .on_key({
            let key = key.to_owned();
            move |s: &mut AppState, event, tx| {
                if tx.focused() != Some(key.as_str()) || event.mods != rune::Mods::default() {
                    return false;
                }
                match event.key {
                    rune::Key::Enter => {
                        if !tx.key_repeat() { action(s, tx); }
                    }
                    rune::Key::Escape => {
                        if !tx.key_repeat() { close_database_actions(s, tx); }
                    }
                    _ => return false,
                }
                true
            }
        })
}

fn database_actions(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let toolbar = row().w_full().gap(4.0).flex_wrap()
        .child(database_action("native-kv-db-prev", "Previous DB", theme, |s, tx| {
            s.kv_switch_db(-1);
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-db-next", "Next DB", theme, |s, tx| {
            s.kv_switch_db(1);
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-tool-toggle", if state.tools.open {
            "Key details"
        } else {
            "Redis tools"
        }, theme, |s, tx| {
            s.kv_toggle_tools();
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-disconnect", "Disconnect", theme, |s, _| {
            if s.kv_can_leave() {
                s.disconnect();
                s.active = crate::types::Section::Connections;
            }
        }));
    let mut picker = row().w_full().gap(4.0).flex_wrap().key("native-kv-db-options");
    for &db in &state.databases {
        let label = if state.db_index == Some(db) {
            format!("DB {db} (current)")
        } else {
            format!("DB {db}")
        };
        picker = picker.child(database_action(
            &format!("native-kv-choose-db-{db}"), &label, theme, move |s, tx| {
                s.kv_choose_db(db);
                close_database_actions(s, tx);
            },
        ));
    }
    col().key("native-kv-db-actions").w_full().min_w(0.0).gap(6.0).padding(8.0)
        .max_h(160.0).scroll(rune::ScrollSpec { stick_bottom: false })
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(toolbar)
        .child(text("Choose DB").font(type_::LABEL))
        .child(picker)
}

fn right_section_tabs(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut tabs = row().h_full().key("native-kv-right-tab-list").role("tablist").focus_group();
    for (key, label, section) in [
        ("native-kv-tab-details", "Key details", Some(None)),
        ("native-kv-tab-console", "Console", Some(Some(tools::Section::Console))),
        ("native-kv-tab-pubsub", "Pub/Sub", Some(Some(tools::Section::PubSub))),
        ("native-kv-tab-monitor", "Monitor", Some(Some(tools::Section::Monitor))),
        ("native-kv-tab-slowlog", "Slow log", None),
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
        let tab = row().key(key).role("tab").label(label).focusable(true).focus_selected(selected)
            .h(40.0).px(12.0).center_y().hover(kit.c.surface_raised)
            .focus_ring(2.0, 0.0, kit.c.border_focus)
            .child(text(label).font(type_::LABEL)
                .color(if selected { theme.text } else { theme.text_secondary }))
            .children(selected.then(|| {
                row().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0)
                    .fill(kit.c.bg_accent).a11y_hidden()
            }))
            .on_press_tx(choose);
        tabs = tabs.child(crate::ui::dialog::focused_enter(tab, key.to_owned(), choose));
    }
    let overview = control("native-kv-quick-overview", "Open overview", theme).on_press_tx(
        |s: &mut AppState, tx: &mut rune::Tx| {
            if s.kv_open_overview() {
                tx.focus("native-kv-overview-refresh", tx.by_keys());
            }
        },
    );
    let context = format!("DB {}{}", state.db_index.unwrap_or(0),
        if state.writable { "" } else { " · Read only" });
    let disclosure_label = format!("{context} {}", if state.db_picker_open { "▴" } else { "▾" });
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
    .label(format!("{context}, {} database actions",
        if state.db_picker_open { "hide" } else { "show" }))
    .help("Database actions");
    row().key("native-kv-section-tabs").w_full().min_w(0.0).h(40.0).shrink()
        .center_y().gap(4.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(row().h_full().min_w(0.0).grow(1.0).scroll_x()
            .child(row().h_full().center_y().gap(8.0).child(tabs).child(overview)))
        .child(disclosure)
}

fn right_detail(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut header = col().key("native-kv-detail-toolbar").w_full().min_w(0.0).gap(4.0)
        .px(12.0).py(8.0).fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base);
    if let Some(key) = &state.selected {
        header = header.child(text(key.clone()).key("native-kv-selected")
            .font(type_::TITLE).color(kit.c.text_base).min_w(0.0).truncate().help(key.clone()));
    } else {
        header = header.child(text("Key details").font(type_::LABEL).color(kit.c.text_base));
    }
    let mut body = col().key("native-kv-detail-content").w_full().gap(8.0).padding(12.0);
    if state.detail_request.is_some() {
        body = body.child(text("Loading value…").key("native-kv-detail-loading").color(kit.c.text_muted));
    } else if let Some(error) = &state.detail_error {
        body = body.child(text(error.clone()).key("native-kv-detail-error").w_full().color(kit.c.text_base).wrap());
    } else if let Some(value) = &state.detail {
        header = header.child(row().w_full().gap(8.0).center_y().flex_wrap()
            .child(text(value.key_type.clone()).key("native-kv-type").color(kit.c.text_muted))
            .child(text(ttl(value.ttl)).key("native-kv-ttl").color(kit.c.text_muted)));
        body = if value.key_type.eq_ignore_ascii_case("string") {
            body.child(super::hex::view(state, value, theme, dark))
        } else if let Some(preview) = &value.collection_preview {
            if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::List(_)) {
                body.child(super::list_page::view(state, preview, value.list_has_next, theme, dark))
            } else if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::Stream(_)) {
                body.child(super::stream_groups::view(state, preview, theme, dark))
            } else if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::Hash { .. }) {
                body.child(super::hash_scan::view(state, preview, theme, dark))
            } else {
                body.child(super::set_scan::view(state, preview, theme, dark))
            }
        } else {
            body.child(text(value.preview.clone()).key("native-kv-value").color(theme.text))
        };
    } else {
        body = body.child(text("Select a key to preview its value.").w_full().color(kit.c.text_muted).wrap());
    }
    if let Some(message) = &state.edit_notice {
        body = body.child(text(message.clone()).key("native-kv-edit-notice").w_full().wrap());
    }
    if state.writable && !state.pane.list_pager.browse_only() && !state.pane.member_scan.browsing && !state.pane.hash_scan.browsing {
        body = body.child(edit_panel(state, theme, dark));
    }
    col().key("native-kv-detail").w_full().min_w(0.0).min_h(0.0).grow(1.0)
        .child(header)
        .child(col().key("native-kv-detail-scroll").w_full().min_w(0.0).min_h(0.0).grow(1.0)
            .scroll_xy().child(body))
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
        panel = panel.child(text(label).key("native-kv-edit-label")).child(
            TextField::new("native-kv-edit-input", &draft.value)
                .height(28.0)
                .width(320.0)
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
    let mut buttons = row().key("native-kv-edit-actions")
        .w(width).max_w(width).min_w(0.0).gap(6.0).flex_wrap();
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
