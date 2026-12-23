//! Entry list and read-only organization memory layout.

use super::*;

impl<'a, S: 'static> MemorySection<'a, S> {
    /// The read-only organization list.
    pub(super) fn org_block(&self, k: &Kit) -> El {
        let state = self.state;

        let mut block = col().key("ai-org-memory-section").w_full().gap(8.0);
        block = block.child(section_title(
            k,
            &mut Vec::new(),
            "ai-org-memory-title".to_owned(),
            t("settings.ai.memory.orgTitle"),
            None,
        ));
        block = block.child(
            text(t("settings.ai.memory.orgReadOnly"))
                .key("ai-org-memory-note")
                .font(TEXT_11)
                .color(k.c.text_muted),
        );
        if state.organization_entries.is_empty() {
            block = block.child(
                text(t("settings.ai.memory.orgEmpty"))
                    .key("ai-org-memory-empty")
                    .font(TEXT_XS)
                    .color(k.c.text_muted),
            );
        } else {
            let mut list = col().key("ai-org-memory-list").w_full().gap(6.0);
            for entry in &state.organization_entries {
                list = list.child(org_row(k, entry));
            }
            block = block.child(list);
        }
        block
    }

    /// The entries list: exports, filters, the candidates bar, the
    /// rows.
    pub(super) fn list_block(&self, k: &Kit, layer: &mut Vec<El>, dark: bool) -> El {
        let state = self.state;

        let mut block = col().key("ai-memory-list-block").w_full().gap(8.0);

        // The heading + the export pair.
        let mut head = row()
            .key("ai-memory-list-head")
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between();
        head = head.child(
            row().key("ai-memory-list-title").gap(4.0).center_y().child(
                text(t("settings.ai.memory.listTitle").to_uppercase())
                    .font(TextStyle::new(13.0, 600.0).lh(19.5).tracking(0.65))
                    .color(k.c.text_faint),
            ),
        );
        let mut export_json = Button::new("JSON")
            .icon(&ICON_DOWNLOAD)
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Large);
        if let Some(f) = &self.on_export {
            let f = Rc::clone(f);
            export_json =
                export_json.on_press_tx(move |s: &mut S, tx| f(s, tx, MemoryExportFormat::Json));
        }
        let mut export_md = Button::new("Markdown")
            .icon(&ICON_DOWNLOAD)
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Large);
        if let Some(f) = &self.on_export {
            let f = Rc::clone(f);
            export_md =
                export_md.on_press_tx(move |s: &mut S, tx| f(s, tx, MemoryExportFormat::Markdown));
        }
        head = head.child(
            row()
                .key("ai-memory-exports")
                .gap(4.0)
                .child(export_json.build(k).key("ai-memory-export-json"))
                .child(export_md.build(k).key("ai-memory-export-markdown")),
        );
        block = block.child(head);

        block = block.child(
            text(t("settings.ai.memory.exportWarning"))
                .key("ai-memory-export-notice")
                .font(TEXT_11)
                .color(k.c.text_muted),
        );

        // React's flex-wrap filter group places its full-width Select fields
        // on separate lines at the settings page's content width.
        let search_lens = Rc::clone(&self.search_edit);
        let search_field = TextField::new("ai-memory-search", &state.search)
            .height(30.0)
            .placeholder(t("settings.ai.memory.searchPlaceholder"))
            .w_full()
            .min_width(180.0)
            .on_edit::<S>(move |s: &mut S| search_lens(s));
        let mut filters = col()
            .key("ai-memory-filters")
            .w_full()
            .gap(8.0)
            .child(search_field.build(dark));

        // Connection select: the all option + the union of known
        // connections and the entries' unknown ids.
        let options = state.connection_options(self.connections);
        let mut conn_labels = vec![t("settings.ai.memory.allConnections").to_owned()];
        let mut conn_values = vec![String::new()];
        for (id, name) in &options {
            conn_labels.push(name.clone());
            conn_values.push(id.clone());
        }
        let conn_current = options
            .iter()
            .find(|(id, _)| *id == state.connection_filter)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| t("settings.ai.memory.allConnections").to_owned());
        let mut conn_select = Select::new("ai-memory-filter-connection", &conn_labels)
            .values(&conn_values)
            .current(Some(&conn_current))
            .label(t("settings.ai.memory.allConnections"))
            .height(36.0)
            .open(state.open_select == Some(MemorySelect::Connection));
        conn_select = wire_select_toggle(
            conn_select,
            MemorySelect::Connection,
            &self.on_select_toggle,
            &self.on_select_close,
        );
        if let Some(f) = &self.on_set_connection_filter {
            let f = Rc::clone(f);
            conn_select =
                conn_select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                    f(s, value.to_owned());
                });
        }
        filters = filters.child(conn_select.build(k, layer));

        // Kind select.
        let mut kind_labels = vec![t("settings.ai.memory.allKinds").to_owned()];
        let mut kind_values = vec![String::new()];
        for kind in MEMORY_KINDS {
            kind_labels.push(t(kind_key(kind)).to_owned());
            kind_values.push(kind.as_str().to_owned());
        }
        let kind_current = if state.kind_filter.is_empty() {
            t("settings.ai.memory.allKinds").to_owned()
        } else {
            MEMORY_KINDS
                .iter()
                .find(|k| k.as_str() == state.kind_filter)
                .map(|k| t(kind_key(*k)).to_owned())
                .unwrap_or_default()
        };
        let mut kind_select = Select::new("ai-memory-filter-kind", &kind_labels)
            .values(&kind_values)
            .current(Some(&kind_current))
            .label(t("settings.ai.memory.allKinds"))
            .height(36.0)
            .open(state.open_select == Some(MemorySelect::Kind));
        kind_select = wire_select_toggle(
            kind_select,
            MemorySelect::Kind,
            &self.on_select_toggle,
            &self.on_select_close,
        );
        if let Some(f) = &self.on_set_kind_filter {
            let f = Rc::clone(f);
            kind_select =
                kind_select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                    f(s, value.to_owned());
                });
        }
        filters = filters.child(kind_select.build(k, layer));

        // Status select.
        let mut status_labels = vec![t("settings.ai.memory.allStatuses").to_owned()];
        let mut status_values = vec![String::new()];
        for status in MEMORY_STATUSES {
            status_labels.push(t(status_key(status)).to_owned());
            status_values.push(status.as_str().to_owned());
        }
        let status_current = if state.status_filter.is_empty() {
            t("settings.ai.memory.allStatuses").to_owned()
        } else {
            MEMORY_STATUSES
                .iter()
                .find(|s| s.as_str() == state.status_filter)
                .map(|s| t(status_key(*s)).to_owned())
                .unwrap_or_default()
        };
        let mut status_select = Select::new("ai-memory-filter-status", &status_labels)
            .values(&status_values)
            .current(Some(&status_current))
            .label(t("settings.ai.memory.allStatuses"))
            .height(36.0)
            .open(state.open_select == Some(MemorySelect::Status));
        status_select = wire_select_toggle(
            status_select,
            MemorySelect::Status,
            &self.on_select_toggle,
            &self.on_select_close,
        );
        if let Some(f) = &self.on_set_status_filter {
            let f = Rc::clone(f);
            status_select =
                status_select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                    f(s, value.to_owned());
                });
        }
        filters = filters.child(status_select.build(k, layer));

        let mut refresh = Button::new("")
            .icon(&ICON_REFRESH)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .help(t("settings.ai.memory.refresh"));
        if let Some(f) = &self.on_refresh {
            let f = Rc::clone(f);
            refresh = refresh.on_press(move |s: &mut S| f(s));
        }
        filters = filters.child(refresh.build(k).key("ai-memory-refresh"));
        block = block.child(filters);

        // The candidates bar.
        block = block.child(self.candidates_bar(k));

        // The error / notice / loading lines.
        if let Some(message) = &state.error {
            block = block.child(text(message.clone()).font(TEXT_XS).color(k.c.danger.fg));
        }
        if let Some(notice) = &state.notice {
            block = block.child(
                text(t(notice))
                    .key("ai-memory-notice")
                    .font(TEXT_XS)
                    .color(k.c.text_accent),
            );
        }
        if state.loading {
            block = block.child(
                text(t("common.loading"))
                    .font(TEXT_XS)
                    .color(k.c.text_muted),
            );
        }

        // The empty state / the list.
        if state.entries.is_empty() && !state.loading {
            block = block.child(
                text(t("settings.ai.memory.empty"))
                    .key("ai-memory-empty")
                    .font(TEXT_XS)
                    .color(k.c.text_muted),
            );
        } else if !state.entries.is_empty() {
            let mut list = col().key("ai-memory-list").w_full().gap(6.0);

            // The select-all bar.
            let mut select_all = Checkbox::new("ai-memory-select-all", state.all_selected())
                .label(t("settings.ai.memory.selectAll"));
            if let Some(f) = &self.on_toggle_all {
                let f = Rc::clone(f);
                select_all = select_all.on_toggle(move |s: &mut S| f(s));
            }
            let mut delete_selected = Button::new(delete_selected_label(state))
                .icon(&ICON_TRASH)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large);
            if state.selected.is_empty() {
                delete_selected = delete_selected.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.on_delete_selected {
                let f = Rc::clone(f);
                delete_selected = delete_selected.on_press(move |s: &mut S| f(s));
            }
            list = list.child(
                row()
                    .key("ai-memory-select-all-row")
                    .gap(8.0)
                    .center_y()
                    .px(4.0)
                    .child(select_all.build(k))
                    .child(delete_selected.build(k).key("ai-memory-delete-selected")),
            );

            for entry in &state.entries {
                list = list.child(self.entry_row(k, layer, dark, entry));
            }
            block = block.child(list);
        }

        block
    }

    /// The candidates bar: the count badge, confirm-all,
    /// show-candidates, merge-selected.
    fn candidates_bar(&self, k: &Kit) -> El {
        let state = self.state;
        let candidate_entries = state.candidate_entries();
        let selected_candidates = state.selected_candidates();
        let i18n = UseI18n::new();

        let mut bar = row()
            .key("ai-memory-candidates")
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .center_y()
            .flex_wrap()
            .radius(k.radius.md)
            .border(1.0, k.c.border_muted.alpha(0.7))
            .fill(k.c.surface_base);

        bar = bar.child(
            row()
                .key("ai-memory-candidates-title")
                .gap(4.0)
                .center_y()
                .child(
                    text(t("settings.ai.memory.candidatesTitle"))
                        .font(TextStyle {
                            weight: 500.0,
                            ..TEXT_XS
                        })
                        .color(k.c.text_muted),
                )
                .child(
                    col()
                        .key("ai-memory-candidate-count")
                        .px(6.0)
                        .radius(999.0)
                        .fill(k.alpha(k.c.text_accent, 0.15))
                        .child(
                            text(state.candidate_count().to_string())
                                .font(TEXT_10)
                                .color(k.c.text_accent),
                        ),
                ),
        );

        let mut confirm_all = Button::new(i18n.t_with_params(
            "settings.ai.memory.confirmAll",
            &[("count", &candidate_entries.len().to_string())],
        ))
        .variant(ButtonVariant::Submit) // React primary
        .control_size(ControlSize::Large);
        if candidate_entries.is_empty() {
            confirm_all = confirm_all.state(State::Disabled).disabled(true);
        } else if let Some(f) = &self.on_confirm_all {
            let f = Rc::clone(f);
            confirm_all = confirm_all.on_press(move |s: &mut S| f(s));
        }
        bar = bar.child(confirm_all.build(k).key("ai-memory-confirm-all"));

        if candidate_entries.is_empty() && state.candidate_count() > 0 {
            let mut show = Button::new(t("settings.ai.memory.showCandidates"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large);
            if let Some(f) = &self.on_set_status_filter {
                let f = Rc::clone(f);
                show = show.on_press(move |s: &mut S| f(s, "candidate".to_owned()));
            }
            bar = bar.child(show.build(k).key("ai-memory-show-candidates"));
        }

        if candidate_entries.len() >= 2 {
            let mut merge = Button::new(i18n.t_with_params(
                "settings.ai.memory.mergeSelected",
                &[("count", &selected_candidates.len().to_string())],
            ))
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Large);
            if selected_candidates.len() < 2 {
                merge = merge.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.on_merge_selected {
                let f = Rc::clone(f);
                merge = merge.on_press(move |s: &mut S| f(s));
            }
            bar = bar.child(merge.build(k).key("ai-memory-merge-selected"));
        }

        bar
    }

    /// One entry row: the checkbox, the meta line / the edit form, the
    /// actions.
    fn entry_row(&self, k: &Kit, _layer: &mut Vec<El>, dark: bool, entry: &AiMemoryEntry) -> El {
        let state = self.state;

        let mut card = row()
            .key(format!("ai-memory-row-{}", entry.id))
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .items_start()
            .radius(k.radius.md)
            .border(1.0, k.c.border_muted.alpha(0.7))
            .fill(k.c.surface_base);

        let mut checkbox = Checkbox::new(
            format!("ai-memory-select-{}", entry.id),
            state.selected.contains(&entry.id),
        )
        .label(entry.subject.clone());
        if let Some(f) = &self.on_toggle_selected {
            let f = Rc::clone(f);
            let id = entry.id.clone();
            checkbox = checkbox.on_toggle(move |s: &mut S| f(s, id.clone()));
        }
        card = card.child(checkbox.build(k));

        // The body: the edit form while editing THIS row, else the
        // read view.
        let editing_this_row = state.editing.as_ref().filter(|edit| edit.id == entry.id);
        if let Some(edit) = editing_this_row {
            let subject_lens = Rc::clone(&self.edit_subject_edit);
            let subject_field = TextField::new("ai-memory-edit-subject", &edit.subject)
                .w_full()
                .on_edit::<S>(move |s: &mut S| subject_lens(s));
            let content_lens = Rc::clone(&self.edit_content_edit);
            let content_field = TextField::new("ai-memory-edit-content", &edit.content)
                .w_full()
                .on_edit::<S>(move |s: &mut S| content_lens(s));
            let mut save = Button::new(t("common.save"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Large);
            if let Some(f) = &self.on_update_row {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                save = save.on_press(move |s: &mut S| f(s, id.clone()));
            }
            let mut cancel = Button::new(t("common.cancel"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large);
            if let Some(f) = &self.on_cancel_edit {
                let f = Rc::clone(f);
                cancel = cancel.on_press(move |s: &mut S| f(s));
            }
            card = card.child(
                col()
                    .key(format!("ai-memory-edit-form-{}", entry.id))
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(subject_field.build(dark))
                    .child(content_field.build(dark))
                    .child(
                        row()
                            .key("ai-memory-edit-buttons")
                            .gap(4.0)
                            .child(save.build(k).key("ai-memory-edit-save"))
                            .child(cancel.build(k).key("ai-memory-edit-cancel")),
                    ),
            );
        } else {
            // The read view: subject + status/kind badges + stale/
            // conflict badges + the meta line, then the content.
            let mut meta = row()
                .key(format!("ai-memory-meta-{}", entry.id))
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(
                    text(entry.subject.clone())
                        .font(TextStyle {
                            weight: 500.0,
                            ..TEXT_XS
                        })
                        .color(k.c.text_base),
                )
                .child(
                    Badge::new(
                        format!("ai-memory-status-{}", entry.id),
                        entry.status.as_str().to_owned(),
                    )
                    .build(dark_of(k)),
                )
                .child(
                    Badge::new(
                        format!("ai-memory-kind-{}", entry.id),
                        entry.kind.as_str().to_owned(),
                    )
                    .build(dark_of(k)),
                );
            if entry.status == datazen_ui_api::AiMemoryStatus::Stale {
                meta = meta.child(
                    Badge::new(
                        format!("ai-memory-stale-{}", entry.id),
                        t("settings.ai.memory.staleReview").to_owned(),
                    )
                    .tone(BadgeTone::Warning)
                    .build(dark_of(k)),
                );
            }
            if entry.conflict.unwrap_or(false) {
                meta = meta.child(
                    Badge::new(
                        format!("ai-memory-conflict-{}", entry.id),
                        t("settings.ai.memory.conflict").to_owned(),
                    )
                    .tone(BadgeTone::Danger)
                    .build(dark_of(k)),
                );
            }
            meta = meta.child(
                text(format!(
                    "{} · {:.2} · {}",
                    entry.scope_type.as_str(),
                    entry.confidence,
                    entry.source.as_str(),
                ))
                .font(TEXT_9)
                .color(k.c.text_muted),
            );
            card = card.child(
                col()
                    .key(format!("ai-memory-body-{}", entry.id))
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(meta)
                    .child(
                        text(entry.content.clone())
                            .font(TEXT_11)
                            .color(k.c.text_muted),
                    ),
            );
        }

        // The actions.
        let mut actions = row()
            .key(format!("ai-memory-actions-{}", entry.id))
            .gap(4.0)
            .center_y();
        if entry.status == datazen_ui_api::AiMemoryStatus::Stale {
            let mut review = Button::new(t("settings.ai.memory.markReviewed"))
                .variant(ButtonVariant::Outline) // React secondary
                .control_size(ControlSize::Large);
            if let Some(f) = &self.on_mark_reviewed {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                review = review.on_press(move |s: &mut S| f(s, id.clone()));
            }
            actions = actions.child(
                review
                    .build(k)
                    .key(format!("ai-memory-review-stale-{}", entry.id)),
            );
        }
        if entry.status == datazen_ui_api::AiMemoryStatus::Candidate {
            let mut confirm = Button::new("")
                .icon(&ICON_CHECK)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .help(t("settings.ai.memory.confirm"));
            if let Some(f) = &self.on_confirm_entry {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                confirm = confirm.on_press(move |s: &mut S| f(s, id.clone()));
            }
            let mut reject = Button::new("")
                .icon(&ICON_X)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .help(t("settings.ai.memory.reject"));
            if let Some(f) = &self.on_reject_entry {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                reject = reject.on_press(move |s: &mut S| f(s, id.clone()));
            }
            actions = actions
                .child(
                    confirm
                        .build(k)
                        .key(format!("ai-memory-confirm-{}", entry.id)),
                )
                .child(
                    reject
                        .build(k)
                        .key(format!("ai-memory-reject-{}", entry.id)),
                );
        }
        let mut edit = Button::new("")
            .icon(&ICON_PENCIL)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .help(t("settings.ai.memory.edit"));
        if let Some(f) = &self.on_begin_edit {
            let f = Rc::clone(f);
            let id = entry.id.clone();
            edit = edit.on_press(move |s: &mut S| f(s, id.clone()));
        }
        let mut delete = Button::new("")
            .icon(&ICON_TRASH)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .help(t("settings.ai.memory.delete"));
        if let Some(f) = &self.on_delete_one {
            let f = Rc::clone(f);
            let id = entry.id.clone();
            delete = delete.on_press(move |s: &mut S| f(s, id.clone()));
        }
        actions = actions
            .child(edit.build(k).key(format!("ai-memory-edit-{}", entry.id)))
            .child(
                delete
                    .build(k)
                    .key(format!("ai-memory-delete-{}", entry.id)),
            );
        card = card.child(actions);

        card
    }
}
