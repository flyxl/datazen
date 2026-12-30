//! Page-level connection, database and scheduling controls.
use super::*;
use crate::ui::kit::KitBorder;
use crate::ui::typography::KitText;

impl<'a, S: 'static> WorkflowForm<'a, S> {
    // ── the page-only connection + database section ────────────────────────

    pub(super) fn connection_select(
        &self,
        key: impl Into<String>,
        empty: &str,
        selected: Option<&str>,
    ) -> Select {
        let choices = self.connections.iter().map(|c| (&c.id, &c.name));
        let field = Select::with_choices(key, empty, choices, selected);
        // A new workflow can hold an unresolved ID until connections have loaded.
        if self.native_create
            && selected.is_some_and(|id| !self.connections.iter().any(|c| c.id == id))
        {
            field.current(selected)
        } else {
            field
        }
    }

    pub(super) fn page_connection_section(
        &self,
        s: &S,
        k: &Kit,
        dark: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let draft = (self.slots.draft)(s);
        let slots = self.slots;
        let mut section = col().gap(PAGE_GAP);

        section = section.child(
            col()
                .gap(4.0)
                .child(muted_label(k, t("hub.workflowConnection")))
                .child(
                    self.connection_select(
                        "workflow-form-connection",
                        "No default connection",
                        draft.connection.as_deref(),
                    )
                    .label(t("hub.workflowConnection"))
                    .exclusive(
                        s,
                        WorkflowFormSelect::Connection,
                        slots.open,
                        slots.set_open,
                        move |s, value| {
                            let draft = (slots.draft_mut)(s);
                            draft.connection = (!value.is_empty()).then(|| value.to_owned());
                        },
                    )
                    .build(k, layer)
                    .h(INPUT_H),
                )
                .child(
                    k.muted_text(t("hub.workflowConnectionHint").to_owned(), hint_style(k))
                        .key("workflow-form-connection-hint"),
                ),
        );

        // The workflow-level database picker (multi-db connections only).
        if self.native_create {
            section = section.child(
                col()
                    .gap(4.0)
                    .child(muted_label(k, t("workflows.form.database")))
                    .child(
                        TextField::standard(
                            "workflow-create-default-db",
                            &draft.create_database_text,
                        )
                        .height(INPUT_H)
                        .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).create_database_text)
                        .on_change(move |s: &mut S, _| {
                            let draft = (slots.draft_mut)(s);
                            draft.database = (!draft.create_database_text.text.is_empty())
                                .then(|| draft.create_database_text.text.clone());
                        })
                        .build(dark),
                    ),
            );
        } else if connection_allows_multi_db(
            self.connections
                .iter()
                .find(|c| Some(c.id.as_str()) == draft.connection.as_deref()),
        ) {
            let conn_id = draft.connection.as_deref().unwrap_or_default();
            let databases = slots.database_names(s, conn_id);
            let loading = (slots.databases_loading)(s).contains(conn_id);
            let mut db_col = col()
                .gap(4.0)
                .child(muted_label(k, t("workflows.form.database")));
            if !databases.is_empty() {
                db_col = db_col.child(
                    Select::with_choices(
                        "workflow-form-database",
                        t("workflows.form.databaseRequired"),
                        databases.iter().map(|db| (db, db)),
                        draft.database.as_deref(),
                    )
                    .label(t("workflows.form.database"))
                    .exclusive(
                        s,
                        WorkflowFormSelect::Database,
                        slots.open,
                        slots.set_open,
                        move |s, value| {
                            let draft = (slots.draft_mut)(s);
                            draft.database = (!value.is_empty()).then(|| value.to_owned());
                        },
                    )
                    .build(k, layer)
                    .h(INPUT_H),
                );
            } else if loading {
                db_col = db_col.child(
                    k.muted_text(
                        t("workflows.form.databaseLoading").to_owned(),
                        hint_style(k),
                    )
                    .key("workflow-form-database-loading"),
                );
            }
            db_col = db_col.child(
                k.muted_text(t("hub.workflowDatabaseHint").to_owned(), hint_style(k))
                    .key("workflow-form-database-hint"),
            );
            section = section.child(db_col);
        }
        section
    }

    // ── the page-only schedule box ────────────────────────────────────────

    pub(super) fn schedule_box(&self, s: &S, k: &Kit, dark: bool) -> El {
        let draft = (self.slots.draft)(s);
        let slots = self.slots;
        let protected = !self.saved_steps.is_empty();
        // `rounded-lg border p-3 space-y-2`
        let mut schedule = crate::ui::layout::full_column("workflow-form-schedule")
            .shrink()
            .gap(COMPACT_GAP)
            .outlined(k, k.radius.lg)
            .padding(PAD_3)
            .child(
                Checkbox::new("workflow-form-schedule-enabled", draft.schedule_enabled)
                    .disabled(protected)
                    .label(t("workflows.schedule.enabled").to_owned())
                    .on_toggle(move |s: &mut S| {
                        let draft = (slots.draft_mut)(s);
                        draft.schedule_enabled = !draft.schedule_enabled;
                    })
                    .build(k),
            );
        if draft.schedule_enabled || protected {
            schedule = schedule.child(
                col()
                    .gap(4.0)
                    .child(muted_label(k, t("workflows.schedule.interval")))
                    .child(
                        TextField::standard(
                            "workflow-form-schedule-interval",
                            &draft.schedule_interval,
                        )
                        .disabled(protected)
                        .height(INPUT_H)
                        .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).schedule_interval)
                        .build(dark),
                    )
                    .child(
                        text(if protected {
                            "Saved schedule is read-only".to_owned()
                        } else {
                            t("workflows.schedule.hint").to_owned()
                        })
                        .key("workflow-form-schedule-hint")
                        .font(hint_style(k))
                        .color(k.c.text_muted),
                    ),
            );
        }
        schedule
    }
}
