//! Narrow Basic SQL drawer over the host's guarded save capability.
use super::widget_editor_drawer::{drawer_panel, mount_drawer_shell};
use crate::{i18n::t, state_def::AppState, types::Section, ui::field::TextField};
use datazen_ui_api::native_dashboard_widget_edit::{Error, LeaseId};
use rune::{col, row, text, El, ScrollSpec, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, TextArea};

pub(crate) struct Draft {
    lease: LeaseId,
    board: String,
    selected: bool,
    title: TextEdit,
    sql: TextEdit,
    databases: Option<datazen_ui_api::native_dashboard_sql_add::DatabaseOptions>,
    databases_open: bool,
}

impl Draft {
    pub(crate) fn prepare(state: &mut AppState, board: &str) -> Result<Self, Error> {
        Self::prepare_with_route(state, board, false)
    }

    pub(super) fn prepare_selected(state: &mut AppState, board: &str) -> Result<Self, Error> {
        Self::prepare_with_route(state, board, true)
    }

    fn prepare_with_route(
        state: &mut AppState,
        board: &str,
        selected: bool,
    ) -> Result<Self, Error> {
        if state.active != Section::Dashboards
            || !supports(state, board, selected)
            || !current_board(state, board, selected)
        {
            return Err(Error::Stale);
        }
        let lease = state
            .desktop
            .prepare_native_basic_dashboard_sql_draft(board)?;
        let databases = state.desktop.native_basic_dashboard_sql_databases(&lease);
        Ok(Self {
            lease,
            board: board.into(),
            selected,
            title: TextEdit::new(String::new()),
            sql: TextEdit::new(String::new()),
            databases,
            databases_open: false,
        })
    }

    pub(crate) fn cancel(self, state: &mut AppState) {
        state
            .desktop
            .cancel_native_basic_dashboard_sql_draft(&self.lease);
    }

    fn owned_by(&self, lease: &LeaseId) -> bool {
        &self.lease == lease
    }

    fn valid_inputs(&self) -> bool {
        self.databases
            .as_ref()
            .is_none_or(|options| options.default.is_some())
            && self.title.preedit().is_none()
            && self.sql.preedit().is_none()
            && !self.title.text.trim().is_empty()
            && !self.sql.text.trim().is_empty()
    }
}

fn supports(state: &AppState, board: &str, selected: bool) -> bool {
    if selected {
        state
            .desktop
            .supports_selected_native_basic_dashboard_sql_draft(board)
    } else {
        state
            .desktop
            .supports_native_basic_dashboard_sql_draft(board)
    }
}

fn current_board(state: &AppState, board: &str, selected: bool) -> bool {
    if selected {
        state.selected_basic_report_owner_is_current(board)
    } else {
        state
            .desktop
            .native_dashboard_board()
            .is_ok_and(|result| result.is_some_and(|actual| actual.id == board))
    }
}

fn cancel(state: &mut AppState, mounted: &LeaseId, tx: &mut Tx) {
    let Some(draft) = state
        .basic_dashboard_sql_draft
        .as_ref()
        .filter(|d| d.owned_by(mounted))
    else {
        return;
    };
    let return_selected_focus = draft.selected
        && state.active == Section::Dashboards
        && state.selected_basic_report_owner_is_current(&draft.board)
        && super::native_selected::basic_report_add_available(state, &draft.board);
    state.cancel_native_dashboard_report();
    if return_selected_focus {
        tx.return_focus(
            super::native_selected::BASIC_REPORT_ADD,
            tx.by_keys() || tx.focus_visible(),
        );
    }
}

fn submit(state: &mut AppState, mounted: &LeaseId) {
    if state.active != Section::Dashboards || !state.dashboard_report_open {
        return;
    }
    let Some(draft) = state
        .basic_dashboard_sql_draft
        .as_ref()
        .filter(|d| d.owned_by(mounted))
    else {
        return;
    };
    if !draft.valid_inputs() {
        return;
    }
    if !supports(state, &draft.board, draft.selected)
        || !current_board(state, &draft.board, draft.selected)
        || !state
            .desktop
            .native_basic_dashboard_sql_draft_current(mounted)
    {
        state.widget_error = Some(t("dashboard.reportNeedsConnection").into());
        return;
    }
    match state.desktop.save_native_basic_dashboard_sql_draft(
        mounted,
        &draft.title.text,
        &draft.sql.text,
    ) {
        Ok(_) => state.cancel_native_dashboard_report(),
        Err(error) => state.widget_error = Some(error),
    }
}

pub(crate) fn overlay(state: &AppState, board: &str, dark: bool, layer: &mut Vec<El>) {
    let Some(draft) = state
        .basic_dashboard_sql_draft
        .as_ref()
        .filter(|d| d.board == board && d.selected == state.uses_exact_dashboard_route())
    else {
        return;
    };
    let k = crate::ui::kit::kit(dark);
    let title = TextField::new("dashboard-basic-draft-title", &draft.title)
        .height(36.0)
        .label(t("dashboard.widgetTitle"))
        .border(1.0, k.c.border_strong)
        .fill(k.c.surface_weak)
        .radius(k.radius.md)
        .on_edit(|s: &mut AppState| {
            &mut s
                .basic_dashboard_sql_draft
                .as_mut()
                .expect("mounted Basic draft")
                .title
        })
        .build(dark);
    let sql = TextArea::new(&draft.sql)
        .rows(6)
        .placeholder("SELECT …")
        .on_edit(|s: &mut AppState| {
            &mut s
                .basic_dashboard_sql_draft
                .as_mut()
                .expect("mounted Basic draft")
                .sql
        })
        .build(k)
        .key("dashboard-basic-draft-sql")
        .label(t("dashboard.sql"))
        .w_full()
        .h(160.0)
        .border(1.0, k.c.border_strong)
        .fill(k.c.surface_weak);
    let label = t("dashboard.newWidget");
    let header = row()
        .w_full()
        .shrink()
        .px(16.0)
        .py(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(text(label).font(k.ty.body).color(k.c.text_base));
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .gap(8.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            text(t("dashboard.widgetTitle"))
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        )
        .child(title)
        .children(draft.databases.as_ref().map(|options| {
            let toggle = draft.lease.clone();
            let close = draft.lease.clone();
            let choose = draft.lease.clone();
            super::report_database_field::build(
                "dashboard-basic-draft-database",
                &options.names,
                options.default.as_deref(),
                draft.databases_open,
                k,
                layer,
                move |s| {
                    if let Some(d) = s
                        .basic_dashboard_sql_draft
                        .as_mut()
                        .filter(|d| d.owned_by(&toggle))
                    {
                        d.databases_open = !d.databases_open;
                    }
                },
                move |s| {
                    if let Some(d) = s
                        .basic_dashboard_sql_draft
                        .as_mut()
                        .filter(|d| d.owned_by(&close))
                    {
                        d.databases_open = false;
                    }
                },
                move |s, database| {
                    if let Some(d) = s
                        .basic_dashboard_sql_draft
                        .as_mut()
                        .filter(|d| d.owned_by(&choose))
                    {
                        if s.desktop
                            .select_native_basic_dashboard_sql_database(&choose, database)
                        {
                            if let Some(options) = d.databases.as_mut() {
                                options.default = Some(database.to_owned());
                            }
                        }
                        d.databases_open = false;
                    }
                },
            )
        }))
        .child(
            text(t("dashboard.sql"))
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        )
        .child(sql);
    if let Some(error) = &state.widget_error {
        body = body.child(
            text(error.clone())
                .key("dashboard-basic-draft-error")
                .role("alert")
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    let lease = draft.lease.clone();
    let save = lease.clone();
    let close = lease.clone();
    let footer = row()
        .w_full()
        .shrink()
        .justify_end()
        .gap(8.0)
        .padding(16.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .child(
            Button::new(t("common.cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press_tx(move |s, tx| cancel(s, &close, tx))
                .build(k)
                .key("dashboard-basic-draft-cancel"),
        )
        .child(
            Button::new(t("common.save"))
                .disabled(!draft.valid_inputs())
                .on_press(move |s| submit(s, &save))
                .build(k)
                .key("dashboard-basic-draft-save"),
        );
    let panel = drawer_panel(k, header, body, footer)
        .role("dialog")
        .label(label)
        .modal_tx(false, move |s: &mut AppState, tx: &mut Tx| {
            cancel(s, &lease, tx)
        });
    mount_drawer_shell(layer, panel);
}
