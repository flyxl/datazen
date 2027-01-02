use super::*;

const PENDING_TITLE: &str = "dashboard-pending-query-title";
const PENDING_SQL: &str = "dashboard-pending-query-sql";
const PENDING_SAVE: &str = "dashboard-pending-query-save";
const PENDING_CANCEL: &str = "dashboard-pending-query-cancel";

pub(super) struct PendingDraft {
    pub(super) target: PendingTarget,
    pub(super) lease: LeaseId,
    pub(super) title: TextEdit,
    pub(super) sql: TextEdit,
    pub(super) opener_ring: bool,
    pub(super) invalid: bool,
}

pub(super) fn pending_input(
    serial: u64,
    field: fn(&mut PendingDraft) -> &mut TextEdit,
) -> impl Fn(&mut AppState) -> &mut TextEdit {
    widget_input(serial, move |edit| {
        let draft = edit.pending.as_mut()?;
        draft.invalid = false;
        Some(field(draft))
    })
}

fn pending_key(widget: Option<&str>) -> String {
    widget
        .map(|id| format!("dashboard-edit-pending-query-{id}"))
        .unwrap_or_else(|| "dashboard-add-pending-query".to_owned())
}

impl AppState {
    fn open_pending_query(&mut self, target: PendingTarget, tx: &mut Tx) {
        if !self.report_board_is_current(&target.board)
            || !self.dashboard.native_dashboard_selection.admits_query_history()
            || self.dashboard.native_dashboard_selection.query_refresh.has_pending()
        {
            return;
        }
        if let Some(id) = target.widget.as_deref() {
            let current = self
                .desktop
                .read_native_dashboard(&target.board)
                .ok()
                .flatten()
                .is_some_and(|r| {
                    r.widgets.iter().any(|w| {
                        w.id == id && w.source == NativeDashboardWidgetSource::PendingQueryReport
                    })
                });
            if !current {
                return;
            }
        }
        let prepared = match self
            .desktop
            .prepare_native_dashboard_pending_query(target.clone())
        {
            Ok(p) => p,
            Err(_) => {
                self.dashboard.native_dashboard_selection.widget_edit.feedback =
                    Some((target.board, "dashboard.pendingQueryStale"));
                return;
            }
        };
        let e = &mut self.dashboard.native_dashboard_selection.widget_edit;
        let Some(serial) = e.serial.checked_add(1) else {
            self.desktop
                .release_native_dashboard_pending_query(prepared.lease_id);
            return;
        };
        e.serial = serial;
        e.feedback = None;
        e.pending = Some(PendingDraft {
            target,
            lease: prepared.lease_id,
            title: TextEdit::new(prepared.title),
            sql: TextEdit::new(prepared.sql),
            opener_ring: tx.by_keys() || tx.focus_visible(),
            invalid: false,
        });
        tx.focus(PENDING_TITLE, tx.by_keys());
    }

    fn finish_pending_query(&mut self, serial: u64, save: bool, tx: &mut Tx) {
        let e = &self.dashboard.native_dashboard_selection.widget_edit;
        if serial != e.serial {
            return;
        }
        let Some(draft) = e.pending.as_ref() else {
            return;
        };
        let active = self.report_board_is_current(&draft.target.board);
        if save && active {
            if !pending_can_save(draft) {
                return;
            }
            let outcome = self.desktop.commit_native_dashboard_pending_query(
                draft.lease.clone(),
                &draft.title.text,
                &draft.sql.text,
            );
            if matches!(outcome, Err(Error::Refused) | Err(Error::InvalidTitle)) {
                if let Some(d) = self.dashboard.native_dashboard_selection.widget_edit.pending.as_mut() {
                    d.invalid = true;
                }
                return;
            }
            if outcome.is_err() {
                self.dashboard.native_dashboard_selection.widget_edit.feedback =
                    Some((draft.target.board.clone(), "dashboard.pendingQueryStale"));
            }
        }
        let Some(draft) = self.dashboard.native_dashboard_selection.widget_edit.pending.take() else {
            return;
        };
        self.desktop
            .release_native_dashboard_pending_query(draft.lease);
        if active {
            tx.return_focus(
                pending_key(draft.target.widget.as_deref()),
                draft.opener_ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }
}

pub(super) fn pending_can_save(draft: &PendingDraft) -> bool {
    valid_title(&draft.title.text)
        && !draft.sql.text.trim().is_empty()
        && draft.sql.text.len() <= 4096
        && draft.title.preedit().is_none()
        && draft.sql.preedit().is_none()
        && !draft.invalid
}

pub(in crate::views::dashboard) fn pending_button(board: &str, widget: Option<&str>, k: &Kit) -> El {
    let key = pending_key(widget);
    let label = t(if widget.is_some() {
        "dashboard.editPendingQuery"
    } else {
        "dashboard.addPendingQuery"
    });
    let target = PendingTarget {
        board: board.into(),
        widget: widget.map(str::to_owned),
    };
    let activate = move |s: &mut AppState, tx: &mut Tx| s.open_pending_query(target.clone(), tx);
    let button = button::regular(label, ButtonVariant::Ghost);
    button::activated(button, k, key, activate)
}

pub(super) fn pending_overlay(
    state: &AppState,
    board: &str,
    draft: &PendingDraft,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    if board != draft.target.board {
        return None;
    }
    let serial = state.dashboard.native_dashboard_selection.widget_edit.serial;
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.finish_pending_query(serial, false, tx);
    let save = move |s: &mut AppState, tx: &mut Tx| s.finish_pending_query(serial, true, tx);
    let title = TextField::standard(PENDING_TITLE, &draft.title)
        .label(t("dashboard.nativeWidgetTitleField"))
        .on_edit(pending_input(serial, |d| &mut d.title))
        .build(dark)
        .w_full();
    let sql = TextArea::new(&draft.sql)
        .placeholder("SELECT ...")
        .rows(6)
        .on_edit(pending_input(serial, |d| &mut d.sql))
        .plain()
        .build(k)
        .field_frame(k, draft.sql.focused)
        .key(PENDING_SQL)
        .w_full()
        .h(154.0);
    let enabled = pending_can_save(draft);
    let (cancel_button, save_button) =
        controls::actions(k, enabled, PENDING_SAVE, save, PENDING_CANCEL, cancel);
    let label = t(if draft.target.widget.is_some() {
        "dashboard.editPendingQuery"
    } else {
        "dashboard.addPendingQuery"
    });
    let close = native_overlay::close_icon(k, "dashboard-pending-query-close", cancel);
    let header = crate::ui::layout::full_row("dashboard-pending-query-header")
        .shrink()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            text(label)
                .flex_width()
                .truncate()
                .font(k.ty.body)
                .color(k.c.text_base),
        )
        .child(close);
    let body = crate::ui::layout::pane("dashboard-pending-query-body")
        .min_w(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(
            col()
                .fit_width()
                .shrink()
                .padding(16.0)
                .gap(10.0)
                .child(
                    text(t("dashboard.pendingQueryScope"))
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(title)
                .child(crate::ui::typography::compact(
                    k,
                    t("dashboard.pendingQuerySql"),
                ))
                .child(sql)
                .children(
                    draft
                        .invalid
                        .then(|| native_overlay::status(k, "dashboard.pendingQueryInvalid", true)),
                ),
        );
    let footer = controls::action_row(cancel_button, save_button)
        .key("dashboard-pending-query-footer")
        .shrink()
        .px(16.0)
        .py(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base);
    let pane = controls::panel(k, "dashboard-pending-query-panel", label, 448.0, cancel)
        .min_w(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
        .child(header)
        .child(body)
        .child(footer);
    Some(native_overlay::side_panel(k, pane))
}
