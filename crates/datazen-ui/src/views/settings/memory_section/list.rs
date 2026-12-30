//! Entry list and read-only organization memory layout.

use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography::KitText;
use crate::views::settings::settings_ui::plain_title;

impl<'a, S: 'static> MemorySection<'a, S> {
    /// The read-only organization list.
    pub(super) fn org_block(&self, k: &Kit) -> El {
        let state = self.state;

        let mut block = layout::stack("ai-org-memory-section", 8.0);
        block = block.child(plain_title(
            k,
            "ai-org-memory-title",
            t("settings.ai.memory.orgTitle"),
        ));
        block = block.child(
            k.muted_text(t("settings.ai.memory.orgReadOnly"), TEXT_11)
                .key("ai-org-memory-note"),
        );
        if state.organization_entries.is_empty() {
            block = block.child(
                k.muted_text(t("settings.ai.memory.orgEmpty"), TEXT_XS)
                    .key("ai-org-memory-empty"),
            );
        } else {
            let mut list = layout::stack("ai-org-memory-list", 6.0);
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

        let mut block = layout::stack("ai-memory-list-block", 8.0);

        // The heading + the export pair.
        let mut head = layout::aligned_row("ai-memory-list-head", 8.0).justify_between();
        head = head.child(row().key("ai-memory-list-title").gap(4.0).center_y().child(
            k.faint_text(
                t("settings.ai.memory.listTitle").to_uppercase(),
                TextStyle::new(13.0, 600.0).lh(19.5).tracking(0.65),
            ),
        ));
        let mut export_json = Button::new("JSON")
            .icon(&ICON_DOWNLOAD)
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Large);
        if let Some(f) = &self.callbacks.on_export {
            let f = Rc::clone(f);
            export_json =
                export_json.on_press_tx(move |s: &mut S, tx| f(s, tx, MemoryExportFormat::Json));
        }
        let mut export_md = Button::new("Markdown")
            .icon(&ICON_DOWNLOAD)
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Large);
        if let Some(f) = &self.callbacks.on_export {
            let f = Rc::clone(f);
            export_md =
                export_md.on_press_tx(move |s: &mut S, tx| f(s, tx, MemoryExportFormat::Markdown));
        }
        head = head.child(
            row()
                .key("ai-memory-exports")
                .gap(4.0)
                .child(export_json.build_keyed(k, "ai-memory-export-json"))
                .child(export_md.build_keyed(k, "ai-memory-export-markdown")),
        );
        block = block.child(head);

        block = block.child(
            k.muted_text(t("settings.ai.memory.exportWarning"), TEXT_11)
                .key("ai-memory-export-notice"),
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
        let mut filters = layout::stack("ai-memory-filters", 8.0).child(search_field.build(dark));

        let mut filter = |field: Select, which, choose: &Option<Rc<dyn Fn(&mut S, String)>>| {
            let mut field = wire_select_toggle(
                field.height(36.0).open(state.open_select == Some(which)),
                which,
                &self.callbacks.on_select_toggle,
                &self.callbacks.on_select_close,
            );
            if let Some(f) = choose.clone() {
                field = field.on_choose(move |s: &mut S, value, _| f(s, value.to_owned()));
            }
            field.build(k, layer)
        };

        // The first known connection wins, including for an unknown id from a saved entry.
        let connections = state.connection_options(self.connections);
        let all = t("settings.ai.memory.allConnections");
        let current = connections
            .iter()
            .find(|(id, _)| *id == state.connection_filter)
            .map_or(all, |(_, name)| name.as_str())
            .to_owned();
        let options = [(String::new(), all.to_owned())]
            .into_iter()
            .chain(connections);
        let field = Select::from_pairs("ai-memory-filter-connection", options)
            .current(Some(&current))
            .label(all);
        filters = filters.child(filter(
            field,
            MemorySelect::Connection,
            &self.callbacks.on_set_connection_filter,
        ));

        let kinds = MEMORY_KINDS.map(|kind| (kind.as_str(), t(kind_key(kind))));
        let statuses = MEMORY_STATUSES.map(|status| (status.as_str(), t(status_key(status))));
        for (key, which, label, choices, current, choose) in [
            (
                "ai-memory-filter-kind",
                MemorySelect::Kind,
                t("settings.ai.memory.allKinds"),
                kinds.as_slice(),
                &state.kind_filter,
                &self.callbacks.on_set_kind_filter,
            ),
            (
                "ai-memory-filter-status",
                MemorySelect::Status,
                t("settings.ai.memory.allStatuses"),
                statuses.as_slice(),
                &state.status_filter,
                &self.callbacks.on_set_status_filter,
            ),
        ] {
            // An unknown saved filter is blank; only the empty value means "all".
            let selected = choices
                .iter()
                .find(|(v, _)| *v == current)
                .map_or("", |(_, label)| *label);
            let options = [("", label)].into_iter().chain(choices.iter().copied());
            let field = Select::from_pairs(key, options)
                .current(Some(if current.is_empty() { label } else { selected }))
                .label(label);
            filters = filters.child(filter(field, which, choose));
        }

        let mut refresh = button::large("", ButtonVariant::Ghost)
            .icon(&ICON_REFRESH)
            .help(t("settings.ai.memory.refresh"));
        if let Some(f) = &self.callbacks.on_refresh {
            let f = Rc::clone(f);
            refresh = refresh.on_press(move |s: &mut S| f(s));
        }
        filters = filters.child(refresh.build_keyed(k, "ai-memory-refresh"));
        block = block.child(filters);

        // The candidates bar.
        block = block.child(self.candidates_bar(k));

        // The error / notice / loading lines.
        if let Some(message) = &state.error {
            block = block.child(k.error_text(message.clone(), TEXT_XS));
        }
        if let Some(notice) = &state.notice {
            block = block.child(k.accent_text(t(notice), TEXT_XS).key("ai-memory-notice"));
        }
        if state.loading {
            block = block.child(k.muted_text(t("common.loading"), TEXT_XS));
        }

        // The empty state / the list.
        if state.entries.is_empty() && !state.loading {
            block = block.child(
                k.muted_text(t("settings.ai.memory.empty"), TEXT_XS)
                    .key("ai-memory-empty"),
            );
        } else if !state.entries.is_empty() {
            let mut list = layout::stack("ai-memory-list", 6.0);

            // The select-all bar.
            let mut select_all = Checkbox::new("ai-memory-select-all", state.all_selected())
                .label(t("settings.ai.memory.selectAll"));
            if let Some(f) = &self.callbacks.on_toggle_all {
                let f = Rc::clone(f);
                select_all = select_all.on_toggle(move |s: &mut S| f(s));
            }
            let mut delete_selected =
                button::large(delete_selected_label(state), ButtonVariant::Ghost).icon(&ICON_TRASH);
            if state.selected.is_empty() {
                delete_selected = delete_selected.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.callbacks.on_delete_selected {
                let f = Rc::clone(f);
                delete_selected = delete_selected.on_press(move |s: &mut S| f(s));
            }
            list = list.child(
                layout::control_group("ai-memory-select-all-row", 8.0)
                    .px(4.0)
                    .child(select_all.build(k))
                    .child(delete_selected.build_keyed(k, "ai-memory-delete-selected")),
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

        let mut bar = layout::full_row("ai-memory-candidates")
            .padding(8.0)
            .gap(8.0)
            .center_y()
            .flex_wrap()
            .radius(k.radius.md)
            .border(1.0, k.c.border_muted.alpha(0.7))
            .fill(k.c.surface_base);

        bar = bar.child(
            layout::control_group("ai-memory-candidates-title", 4.0)
                .child(k.muted_text(
                    t("settings.ai.memory.candidatesTitle"),
                    TextStyle {
                        weight: 500.0,
                        ..TEXT_XS
                    },
                ))
                .child(
                    col()
                        .key("ai-memory-candidate-count")
                        .px(6.0)
                        .radius(999.0)
                        .fill(k.alpha(k.c.text_accent, 0.15))
                        .child(k.accent_text(state.candidate_count().to_string(), TEXT_10)),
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
        } else if let Some(f) = &self.callbacks.on_confirm_all {
            let f = Rc::clone(f);
            confirm_all = confirm_all.on_press(move |s: &mut S| f(s));
        }
        bar = bar.child(confirm_all.build_keyed(k, "ai-memory-confirm-all"));

        if candidate_entries.is_empty() && state.candidate_count() > 0 {
            let mut show =
                button::large(t("settings.ai.memory.showCandidates"), ButtonVariant::Ghost);
            if let Some(f) = &self.callbacks.on_set_status_filter {
                let f = Rc::clone(f);
                show = show.on_press(move |s: &mut S| f(s, "candidate".to_owned()));
            }
            bar = bar.child(show.build_keyed(k, "ai-memory-show-candidates"));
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
            } else if let Some(f) = &self.callbacks.on_merge_selected {
                let f = Rc::clone(f);
                merge = merge.on_press(move |s: &mut S| f(s));
            }
            bar = bar.child(merge.build_keyed(k, "ai-memory-merge-selected"));
        }

        bar
    }

    /// One entry row: the checkbox, the meta line / the edit form, the
    /// actions.
    fn entry_row(&self, k: &Kit, _layer: &mut Vec<El>, dark: bool, entry: &AiMemoryEntry) -> El {
        let state = self.state;

        let mut card = layout::full_row(format!("ai-memory-row-{}", entry.id))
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
        if let Some(f) = &self.callbacks.on_toggle_selected {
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
            if let Some(f) = &self.callbacks.on_update_row {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                save = save.on_press(move |s: &mut S| f(s, id.clone()));
            }
            let mut cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
            if let Some(f) = &self.callbacks.on_cancel_edit {
                let f = Rc::clone(f);
                cancel = cancel.on_press(move |s: &mut S| f(s));
            }
            card = card.child(
                layout::split_column(format!("ai-memory-edit-form-{}", entry.id))
                    .gap(4.0)
                    .child(subject_field.build(dark))
                    .child(content_field.build(dark))
                    .child(
                        row()
                            .key("ai-memory-edit-buttons")
                            .gap(4.0)
                            .child(save.build_keyed(k, "ai-memory-edit-save"))
                            .child(cancel.build_keyed(k, "ai-memory-edit-cancel")),
                    ),
            );
        } else {
            // The read view: subject + status/kind badges + stale/
            // conflict badges + the meta line, then the content.
            let mut meta = layout::control_group(format!("ai-memory-meta-{}", entry.id), 6.0)
                .flex_wrap()
                .child(k.base_text(
                    entry.subject.clone(),
                    TextStyle {
                        weight: 500.0,
                        ..TEXT_XS
                    },
                ))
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
            meta = meta.child(k.muted_text(
                format!(
                    "{} · {:.2} · {}",
                    entry.scope_type.as_str(),
                    entry.confidence,
                    entry.source.as_str(),
                ),
                TEXT_9,
            ));
            card = card.child(
                layout::split_column(format!("ai-memory-body-{}", entry.id))
                    .gap(4.0)
                    .child(meta)
                    .child(k.muted_text(entry.content.clone(), TEXT_11)),
            );
        }

        // The actions.
        let mut actions = layout::control_group(format!("ai-memory-actions-{}", entry.id), 4.0);
        if entry.status == datazen_ui_api::AiMemoryStatus::Stale {
            let mut review = Button::new(t("settings.ai.memory.markReviewed"))
                .variant(ButtonVariant::Outline) // React secondary
                .control_size(ControlSize::Large);
            if let Some(f) = &self.callbacks.on_mark_reviewed {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                review = review.on_press(move |s: &mut S| f(s, id.clone()));
            }
            actions = actions
                .child(review.build_keyed(k, format!("ai-memory-review-stale-{}", entry.id)));
        }
        if entry.status == datazen_ui_api::AiMemoryStatus::Candidate {
            let mut confirm = button::large("", ButtonVariant::Ghost)
                .icon(&ICON_CHECK)
                .help(t("settings.ai.memory.confirm"));
            if let Some(f) = &self.callbacks.on_confirm_entry {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                confirm = confirm.on_press(move |s: &mut S| f(s, id.clone()));
            }
            let mut reject = button::large("", ButtonVariant::Ghost)
                .icon(&ICON_X)
                .help(t("settings.ai.memory.reject"));
            if let Some(f) = &self.callbacks.on_reject_entry {
                let f = Rc::clone(f);
                let id = entry.id.clone();
                reject = reject.on_press(move |s: &mut S| f(s, id.clone()));
            }
            actions = actions
                .child(confirm.build_keyed(k, format!("ai-memory-confirm-{}", entry.id)))
                .child(reject.build_keyed(k, format!("ai-memory-reject-{}", entry.id)));
        }
        let mut edit = button::large("", ButtonVariant::Ghost)
            .icon(&ICON_PENCIL)
            .help(t("settings.ai.memory.edit"));
        if let Some(f) = &self.callbacks.on_begin_edit {
            let f = Rc::clone(f);
            let id = entry.id.clone();
            edit = edit.on_press(move |s: &mut S| f(s, id.clone()));
        }
        let mut delete = button::large("", ButtonVariant::Ghost)
            .icon(&ICON_TRASH)
            .help(t("settings.ai.memory.delete"));
        if let Some(f) = &self.callbacks.on_delete_one {
            let f = Rc::clone(f);
            let id = entry.id.clone();
            delete = delete.on_press(move |s: &mut S| f(s, id.clone()));
        }
        actions = actions
            .child(edit.build_keyed(k, format!("ai-memory-edit-{}", entry.id)))
            .child(delete.build_keyed(k, format!("ai-memory-delete-{}", entry.id)));
        card = card.child(actions);

        card
    }
}
