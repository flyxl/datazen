//! Native Redis workbench layout and cached detail editor.
use super::{control, folders, tools, tree, AppState, KvWorkbench, TextField, MAX_KEYS};
use rune::{
    col, row, text,
    tok::{self, type_},
    El,
};

#[path = "native_kv_overview_page.rs"]
mod overview_page;
#[path = "native_kv_overview_quick.rs"]
mod overview_quick;
#[path = "native_kv_render_right.rs"]
mod right_panel;

fn ttl(value: i64) -> String {
    match value {
        -2 => "Key expired or missing".into(),
        -1 => "No expiry".into(),
        n if n >= 0 => format!("TTL: {n}s"),
        _ => "TTL unavailable".into(),
    }
}

pub(super) fn redis_workbench(
    app: &AppState,
    state: &KvWorkbench,
    theme: tok::Theme,
    dark: bool,
) -> El {
    if state.overview_visible {
        return overview_page::view(app, state, theme, dark);
    }
    let console = state.tools.open && state.tools.section == tools::Section::Console;
    let keys = match &state.server_folders {
        Some(folder) => folders::view(folder, theme),
        None => tree::key_list(state, theme),
    };
    let (search_connection, search_session) = state.tab_owner();
    let search_connection = search_connection.to_owned();
    let search_pane = state
        .database_tabs()
        .find(|(_, _, selected)| *selected)
        .map(|(_, id, _)| id.to_owned());
    // The existing view generation retires on pane swap, Overview and workspace hide.
    let search_view_epoch = state.tool_view_epoch;
    let tree_toggle = control(
        "native-kv-tree-toggle",
        if state.tree_mode {
            "Flat list"
        } else {
            "Key tree"
        },
        theme,
    )
    .on_press(|s: &mut AppState| {
        if let Some(vm) = &mut s.native_kv {
            vm.tree_mode = !vm.tree_mode;
        }
    });
    let filter_controls = row()
        .key("native-kv-filter-row")
        .center_y()
        .gap(4.0)
        .child(
            control(
                "native-kv-type-filter",
                &format!("Type: {}", state.key_type.token().unwrap_or("all")),
                theme,
            )
            .focus_selected(state.key_type.token().is_some())
            .on_press(|s: &mut AppState| s.kv_adjust_scan(true)),
        )
        .child(
            control(
                "native-kv-persistent-filter",
                if state.persistent {
                    "No expiry only"
                } else {
                    "Any TTL"
                },
                theme,
            )
            .focus_selected(state.persistent)
            .on_press(|s: &mut AppState| s.kv_adjust_scan(false)),
        );
    let mut actions = row()
        .key("native-kv-existing-actions")
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(4.0)
        .flex_wrap()
        .child(
            control("native-kv-exact", "Open exact key", theme)
                .on_press(AppState::kv_lookup_exact_key),
        )
        .child(
            control(
                "native-kv-server-folders",
                if state.server_folders.is_some() {
                    "Back to scanned list"
                } else {
                    "Browse server folders"
                },
                theme,
            )
            .on_press(AppState::kv_toggle_server_folders),
        );
    if state.server_folders.is_none()
        && state.scan_error.is_none()
        && (state.started || !state.keys.is_empty())
    {
        actions = actions.child(
            text(format!("{} keys loaded", state.keys.len()))
                .key("native-kv-loaded")
                .font(type_::LABEL)
                .color(theme.text),
        );
    }
    let mut left = col()
        .key("native-kv-list")
        .h_full()
        .gap(4.0)
        .child(actions.children(super::typed_create::launcher(state, theme)))
        .child(
            row()
                .key("native-kv-search-row")
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(4.0)
                .flex_wrap()
                .child(
                    row()
                        .min_w(112.0)
                        .grow(1.0)
                        .center_y()
                        .gap(4.0)
                        .child(
                            TextField::new("native-kv-pattern", &state.filter)
                                .height(28.0)
                                .width(72.0)
                                .placeholder("Search keys")
                                .on_edit(|s: &mut AppState| {
                                    s.native_kv
                                        .as_mut()
                                        .map(|vm| &mut vm.filter)
                                        .unwrap_or(&mut s.native_kv_unused_input)
                                })
                                .on_key(move |s: &mut AppState, event, tx| {
                                    if event.mods != rune::Mods::default()
                                        || !matches!(
                                            event.key,
                                            rune::Key::Enter | rune::Key::Escape
                                        )
                                        || s.active != crate::types::Section::Workspace
                                        || s.desktop_connection.as_deref()
                                            != Some(search_connection.as_str())
                                        || !s.native_kv.as_ref().is_some_and(|vm| {
                                            vm.tab_owner()
                                                == (search_connection.as_str(), search_session)
                                                && vm.tool_view_epoch == search_view_epoch
                                                && search_pane.as_deref().is_some_and(|pane| {
                                                    vm.database_tabs().any(|(_, id, selected)| {
                                                        selected && id == pane
                                                    })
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
                                .build(dark)
                                .grow(1.0)
                                .min_w(64.0),
                        )
                        .child(
                            control("native-kv-pattern-apply", "Filter", theme)
                                .on_press(AppState::kv_apply_pattern),
                        ),
                )
                .child(filter_controls),
        );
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
    } else if state.server_folders.is_none() && state.scan_error.is_none() && state.keys.is_empty()
    {
        let filtered = state.pattern != "*" || state.key_type.token().is_some() || state.persistent;
        let label = if filtered {
            "No matching keys."
        } else {
            "No keys found in this scan."
        };
        left = left.child(text(label).key("native-kv-empty"));
    }
    if let Some(error) = &state.scan_error {
        left = left.child(
            text(error.clone())
                .key("native-kv-scan-error")
                .w_full()
                .wrap(),
        );
    }
    left = left
        .children(super::loaded_marks::view(state, theme, dark))
        .children(super::typed_create::status(state, theme));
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

    let left = super::string_search::left_view(state, theme, dark, console, left, tree_toggle);

    let detail = || right_panel::detail(state, theme, dark);

    let nav = right_panel::tabs(state, theme, dark);
    let root = col()
        .key("native-redis-workbench")
        .w_full()
        .h_full()
        .color(theme.text);
    // Keep the shared right column header outside each body scroll. The
    // Console reuses its existing bottom-pinned input and output viewport.
    let right = col()
        .key(if console {
            "native-kv-console-pane"
        } else {
            "native-kv-right-pane"
        })
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(nav)
        .children(
            state
                .db_picker_open
                .then(|| database_actions(state, theme, dark)),
        )
        .child(if state.slowlog_visible {
            super::slowlog::view(
                &state.pane.slowlog,
                theme,
                dark,
                AppState::kv_refresh_slowlog,
            )
        } else if state.tools.open {
            tools::view(state, theme, dark)
        } else {
            detail()
        });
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
    control(key, label, theme).on_press_tx(action).on_key({
        let key = key.to_owned();
        move |s: &mut AppState, event, tx| {
            if tx.focused() != Some(key.as_str()) || event.mods != rune::Mods::default() {
                return false;
            }
            match event.key {
                rune::Key::Enter => {
                    if !tx.key_repeat() {
                        action(s, tx);
                    }
                }
                rune::Key::Escape => {
                    if !tx.key_repeat() {
                        close_database_actions(s, tx);
                    }
                }
                _ => return false,
            }
            true
        }
    })
}

fn database_actions(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let toolbar = row()
        .w_full()
        .gap(4.0)
        .flex_wrap()
        .child(database_action(
            "native-kv-db-prev",
            "Previous DB",
            theme,
            |s, tx| {
                s.kv_switch_db(-1);
                close_database_actions(s, tx);
            },
        ))
        .child(database_action(
            "native-kv-db-next",
            "Next DB",
            theme,
            |s, tx| {
                s.kv_switch_db(1);
                close_database_actions(s, tx);
            },
        ))
        .child(database_action(
            "native-kv-tool-toggle",
            if state.tools.open {
                "Key details"
            } else {
                "Redis tools"
            },
            theme,
            |s, tx| {
                s.kv_toggle_tools();
                close_database_actions(s, tx);
            },
        ))
        .child(
            database_action("native-kv-tab-monitor", "Monitor", theme, |s, tx| {
                if s.kv_show_tools(Some(tools::Section::Monitor)) {
                    close_database_actions(s, tx);
                }
            })
            .focus_selected(state.tools.open && state.tools.section == tools::Section::Monitor),
        )
        .child(database_action(
            "native-kv-quick-overview",
            "Open overview",
            theme,
            |s, tx| {
                if s.kv_open_overview() {
                    tx.focus("native-kv-overview-refresh", tx.by_keys());
                }
            },
        ))
        .child(database_action(
            "native-kv-disconnect",
            "Disconnect",
            theme,
            |s, _| {
                if s.kv_can_leave() {
                    s.disconnect();
                    s.active = crate::types::Section::Connections;
                }
            },
        ));
    let mut picker = row()
        .w_full()
        .gap(4.0)
        .flex_wrap()
        .key("native-kv-db-options");
    for &db in &state.databases {
        let label = if state.db_index == Some(db) {
            format!("DB {db} (current)")
        } else {
            format!("DB {db}")
        };
        picker = picker.child(database_action(
            &format!("native-kv-choose-db-{db}"),
            &label,
            theme,
            move |s, tx| {
                s.kv_choose_db(db);
                close_database_actions(s, tx);
            },
        ));
    }
    col()
        .key("native-kv-db-actions")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .padding(8.0)
        .max_h(160.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(toolbar)
        .child(
            text(if state.writable {
                "Choose DB"
            } else {
                "Choose DB · Read only"
            })
            .font(type_::LABEL),
        )
        .child(picker)
}
