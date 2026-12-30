//! Key operations share the available width of the scrollable tools column.
use super::super::DatabasePickerKind;
use super::{
    control, current_delete_scope, delete_scope, event, tool_input, tool_output, zip_export_keys,
    AppState, KvTool, KvWorkbench, Section, TextField, ALL_SCROLL, DELETE_REVIEW_CANCEL,
    DELETE_REVIEW_ORIGIN, ZIP_HEADING,
};
use crate::ui::layout;
use crate::ui::layout::Flexible;
use rune::{col, row, text, tok::Theme, El, Tx};

pub(super) fn view(root: El, state: &KvWorkbench, theme: Theme, dark: bool) -> El {
    let width = rune::memo::layout_size(ALL_SCROLL)
        .map(|[width, _]| width)
        .unwrap_or(160.0);
    let available = (width - 12.0).max(1.0);
    let root = super::console::view(root, state, theme, dark, Some(available));
    let root = super::monitor(root, state, theme, dark);
    let heading = super::pubsub::heading(theme);
    let root = root.child(heading).child(
        control("native-kv-open-pubsub", "Open Pub/Sub", theme).on_press(|s: &mut AppState| {
            s.kv_show_tools(Some(Section::PubSub));
        }),
    );
    // The section tabs are a sibling above this viewport. Scroll the
    // entire legacy controls stack instead of only its last child.
    let controls = root
        .w_full()
        .child(value_search(state, theme, dark, available))
        .child(management(state, theme, dark, available))
        .children(super::super::typed_create::tools_entry(state, theme))
        .child(files(state, theme, dark, available))
        .child(zip(state, theme, dark, available))
        .child(review(state, theme, dark, available))
        // Reserve real output height independently of the controls stack.
        .child(
            layout::full_column("native-kv-all-output")
                .h(180.0)
                .child(tool_output(state, theme)),
        );
    layout::full_column(ALL_SCROLL)
        .flex_pane()
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(controls)
}

fn value_search(state: &KvWorkbench, theme: Theme, dark: bool, available: f32) -> El {
    let panel = &state.tools;
    let button = |key, label, op: KvTool| {
        control(key, label, theme).on_press(move |s: &mut AppState| s.kv_tool(op.clone()))
    };
    let search = tool_input("native-kv-value-search", &panel.search, |p| &mut p.search)
        .width(available.min(260.0))
        .build(dark);
    row()
        .gap(6.0)
        .flex_wrap()
        .child(search)
        .child(
            control(
                "native-kv-value-search-start",
                "Search String values",
                theme,
            )
            .on_press(|s: &mut AppState| {
                if let Some(vm) = &s.native_kv {
                    let op = KvTool::SearchStart {
                        query: vm.tools.search.text.clone(),
                        pattern: vm.pattern.clone(),
                    };
                    s.kv_tool(op);
                }
            }),
        )
        .child(button(
            "native-kv-value-search-next",
            "Next search batch",
            KvTool::SearchNext,
        ))
        .child(button(
            "native-kv-value-search-stop",
            "Stop search",
            KvTool::SearchStop,
        ))
}

fn management(state: &KvWorkbench, theme: Theme, dark: bool, available: f32) -> El {
    let panel = &state.tools;
    if state.writable {
        let key = tool_input("native-kv-manage-key", &panel.key_input, |p| {
            &mut p.key_input
        })
        .width(available.min(220.0))
        .build(dark);
        let value = tool_input("native-kv-manage-value", &panel.value_input, |p| {
            &mut p.value_input
        })
        .width(available.min(220.0))
        .build(dark);
        let mut controls = row().gap(6.0).flex_wrap().child(key).child(value).child(
            control("native-kv-create", "Create String", theme).on_press(|s: &mut AppState| {
                event(s, |p| KvTool::CreateString {
                    key: p.key_input.text.clone(),
                    value: p.value_input.text.clone(),
                });
            }),
        );
        if let Some(selected) = &state.selected {
            let selected_rename = selected.clone();
            let selected_delete = selected.clone();
            controls = controls
                .child(
                    control("native-kv-rename", "Rename selected", theme).on_press(
                        move |s: &mut AppState| {
                            event(s, |p| KvTool::RenameKey {
                                key: selected_rename.clone(),
                                target: p.key_input.text.clone(),
                            });
                        },
                    ),
                )
                .child(
                    control("native-kv-delete", "Delete exact selected key", theme).on_press(
                        move |s: &mut AppState| {
                            event(s, |p| KvTool::DeleteKey {
                                key: selected_delete.clone(),
                                confirmation: p.key_input.text.clone(),
                            });
                        },
                    ),
                );
        }
        col()
            .gap(4.0)
            .child(
                text("Key management: name / value. Type the selected name to confirm deletion.")
                    .color(theme.text),
            )
            .child(controls)
    } else {
        col()
    }
}

fn files(state: &KvWorkbench, theme: Theme, dark: bool, available: f32) -> El {
    let panel = &state.tools;
    let button = |key, label, op: KvTool| {
        control(key, label, theme).on_press(move |s: &mut AppState| s.kv_tool(op.clone()))
    };
    let selected = state.selected.clone();
    let mut files = row().gap(6.0).flex_wrap();
    if let Some(key) = selected.as_ref() {
        files = files.child(button(
            "native-kv-key-properties",
            "Key properties",
            KvTool::KeyProperties(key.clone()),
        ));
        if state
            .detail
            .as_ref()
            .is_some_and(|detail| detail.key_type == "string")
        {
            files = files
                .child(
                    control(
                        "native-kv-codec",
                        &format!("Codec: {}", panel.codec.token()),
                        theme,
                    )
                    .on_press(|s: &mut AppState| {
                        if let Some(vm) = s.native_kv.as_mut() {
                            vm.tools.codec = vm.tools.codec.next();
                        }
                    }),
                )
                .child(button(
                    "native-kv-decode-string",
                    "Decode selected String",
                    KvTool::DecodeString {
                        key: key.clone(),
                        codec: panel.codec,
                    },
                ));
        }
        if state
            .detail
            .as_ref()
            .is_some_and(|detail| detail.key_type == "stream")
        {
            let group = tool_input("native-kv-stream-group", &panel.stream_group, |p| {
                &mut p.stream_group
            })
            .width(available.min(160.0))
            .build(dark);
            files = files
                .child(button(
                    "native-kv-stream-groups",
                    "Stream groups",
                    KvTool::StreamGroups(key.clone()),
                ))
                .child(text("Group").color(theme.text))
                .child(group);
            for (control_key, label, mode) in [
                ("native-kv-stream-consumers", "Consumers", 0),
                ("native-kv-stream-pending", "Pending entries", 1),
                (
                    "native-kv-stream-create",
                    "Create group from first entry",
                    2,
                ),
            ] {
                if mode == 2 && !state.writable {
                    continue;
                }
                let stream = key.clone();
                files = files.child(control(control_key, label, theme).on_press(
                    move |s: &mut AppState| {
                        event(s, |p| match mode {
                            0 => KvTool::StreamConsumers {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                            1 => KvTool::StreamPending {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                            _ => KvTool::StreamCreateGroup {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                        });
                    },
                ));
            }
            if state.writable {
                let id = tool_input("native-kv-stream-entry", &panel.stream_entry, |p| {
                    &mut p.stream_entry
                })
                .width(available.min(180.0))
                .build(dark);
                let stream = key.clone();
                files = files
                    .child(text("Pending ID").color(theme.text))
                    .child(id)
                    .child(
                        control("native-kv-stream-ack", "Acknowledge exact ID", theme).on_press(
                            move |s: &mut AppState| {
                                event(s, |p| KvTool::StreamAck {
                                    key: stream.clone(),
                                    group: p.stream_group.text.clone(),
                                    entry: p.stream_entry.text.clone(),
                                });
                            },
                        ),
                    );
            }
        }
    }
    files
}

fn zip(state: &KvWorkbench, theme: Theme, dark: bool, available: f32) -> El {
    let panel = &state.tools;
    let mut zip = row().gap(6.0).flex_wrap();
    if let Some(keys) = zip_export_keys(state) {
        let expected = state.database_tool_route();
        let scan = state.pane.mark_scan_epoch;
        zip = zip.child(
            control(
                "native-kv-export",
                if panel.export_keys.is_empty() {
                    "Export selected ZIP"
                } else {
                    "Export marked keys ZIP"
                },
                theme,
            )
            .on_press_tx(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !s.native_kv.as_ref().is_some_and(|vm| {
                    expected.is_some()
                        && vm.database_tool_route() == expected
                        && vm.pane.mark_scan_epoch == scan
                        && zip_export_keys(vm).as_deref() == Some(keys.as_slice())
                }) {
                    return;
                }
                let keys = keys.clone();
                DatabasePickerKind::Export.choose(s, tx, move |s, path| {
                    if s.native_kv.as_ref().is_some_and(|vm| {
                        vm.pane.mark_scan_epoch == scan
                            && zip_export_keys(vm).as_deref() == Some(keys.as_slice())
                    }) {
                        s.kv_tool(KvTool::Export { keys, path });
                    }
                });
            }),
        );
    }
    if let Some(key) = state.selected.as_ref() {
        let key = key.clone();
        let marked = panel.export_keys.contains(&key);
        if marked || panel.export_keys.len() < 128 {
            zip = zip.child(
                control(
                    "native-kv-mark-export",
                    if marked { "Unmark key" } else { "Mark key" },
                    theme,
                )
                .on_press(move |s: &mut AppState| {
                    if let Some(vm) = s.native_kv.as_mut() {
                        vm.tools.retire_delete_review();
                        if !vm.tools.export_keys.remove(&key) && vm.tools.export_keys.len() < 128 {
                            vm.tools.export_keys.insert(key.clone());
                        }
                    }
                }),
            );
        }
    }
    if !panel.export_keys.is_empty() {
        zip = zip.child(
            control(
                "native-kv-clear-export",
                &format!("Clear {} marked", panel.export_keys.len()),
                theme,
            )
            .on_press(|s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.clear_marked();
                }
            }),
        );
    }
    if state.writable {
        zip = zip.child(
            control("native-kv-import", "Import ZIP without overwriting", theme).on_press_tx(
                |s: &mut AppState, tx: &mut rune::Tx| {
                    DatabasePickerKind::Import
                        .choose(s, tx, |s, path| s.kv_tool(KvTool::Import { path }));
                },
            ),
        );
    }
    col()
        .fit_width()
        .gap(4.0)
        .child(
            text("Redis ZIP tools")
                .key(ZIP_HEADING)
                .color(theme.text)
                .focusable(true),
        )
        .children(
            (state.selected.is_none() && panel.export_keys.is_empty()).then(|| {
                text(if state.writable {
                    "Select a key for selected export. Import does not overwrite existing keys."
                } else {
                    "Select a key for selected export. Import is unavailable in read-only mode."
                })
                .color(theme.text_secondary)
                .wrap()
            }),
        )
        .child(zip)
        .children(super::super::zip_pattern::view(
            state,
            available.min(224.0),
            theme,
            dark,
        ))
}

fn review(state: &KvWorkbench, theme: Theme, dark: bool, available: f32) -> El {
    let panel = &state.tools;
    let mut review = col();
    if let Some(scope) = delete_scope(state) {
        if let Some(ticket) = panel
            .delete_review
            .as_ref()
            .filter(|ticket| ticket.scope == scope)
        {
            let label = format!(
                "To delete these keys from DB {}, type DELETE {}.",
                ticket.scope.db,
                ticket.scope.keys.len(),
            );
            let names = ticket
                .scope
                .keys
                .iter()
                .map(|key| format!("{key:?}"))
                .collect::<Vec<_>>()
                .join("\n");
            let field_ticket = ticket.clone();
            let submit_ticket = ticket.clone();
            let cancel_ticket = ticket.clone();
            review = review
                .child(text(label).color(theme.text))
                .child(
                    col()
                        .h(80.0)
                        .scroll_xy()
                        .child(text(names).key("native-kv-delete-preview")),
                )
                .child(
                    row()
                        .gap(5.0)
                        .flex_wrap()
                        .child(
                            TextField::new("native-kv-delete-confirm", &panel.delete_confirmation)
                                .height(28.0)
                                .width(available.min(170.0))
                                .on_edit(move |s: &mut AppState| {
                                    if current_delete_scope(s, &field_ticket.scope)
                                        && s.native_kv.as_ref().is_some_and(|vm| {
                                            vm.tools.delete_review.as_ref() == Some(&field_ticket)
                                        })
                                    {
                                        return &mut s
                                            .native_kv
                                            .as_mut()
                                            .expect("current review")
                                            .tools
                                            .delete_confirmation;
                                    }
                                    &mut s.detached_input
                                })
                                .build(dark),
                        )
                        .child(
                            control("native-kv-delete-marked", "Delete reviewed keys", theme)
                                .on_press(move |s: &mut AppState| {
                                    if !current_delete_scope(s, &submit_ticket.scope) {
                                        return;
                                    }
                                    let Some(vm) = s.native_kv.as_mut() else {
                                        return;
                                    };
                                    if !vm.can_change_view() {
                                        return;
                                    }
                                    // Exact ticket is consumed before dispatch, including a
                                    // synchronous adapter rejection. Never retry implicitly.
                                    if let Some(tool) = vm.tools.take_delete_review(&submit_ticket)
                                    {
                                        s.kv_tool(tool);
                                    }
                                }),
                        )
                        .child({
                            let cancel = move |s: &mut AppState, tx: &mut Tx| {
                                if !current_delete_scope(s, &cancel_ticket.scope) {
                                    return;
                                }
                                if let Some(vm) = s.native_kv.as_mut() {
                                    if vm.tools.delete_review.as_ref() == Some(&cancel_ticket) {
                                        vm.tools.retire_delete_review();
                                        tx.focus(cancel_ticket.origin, tx.by_keys());
                                    }
                                }
                            };
                            crate::ui::dialog::on_activate(
                                control(DELETE_REVIEW_CANCEL, "Cancel", theme),
                                DELETE_REVIEW_CANCEL.to_owned(),
                                cancel,
                            )
                        }),
                );
        } else {
            review = review.child(
                control(
                    DELETE_REVIEW_ORIGIN,
                    "Review marked keys for deletion",
                    theme,
                )
                .on_press(move |s: &mut AppState| {
                    if !current_delete_scope(s, &scope) {
                        return;
                    }
                    if let Some(vm) = s.native_kv.as_mut() {
                        if !vm
                            .tools
                            .delete_review
                            .as_ref()
                            .is_some_and(|r| r.scope == scope)
                            && vm.can_change_view()
                        {
                            vm.tools
                                .start_delete_review(scope.clone(), DELETE_REVIEW_ORIGIN);
                        }
                    }
                }),
            );
        }
    }
    review
}
