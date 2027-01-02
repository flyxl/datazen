//! Manual/captured report creation admission, owner, actions and button.
use super::*;

const ADD: &str = "dashboard-exact-add-report";
const ADD_CAPTURE: &str = "dashboard-exact-add-captured-query-report";
pub(super) const CREATE_INPUT: &str = "dashboard-report-create-title";

pub(super) struct CreateDraft {
    pub(super) board: String,
    pub(super) captured: bool,
    pub(super) lease: LeaseId,
    pub(super) choices: Vec<datazen_ui_api::native_dashboard_widget_edit::WorkflowChoice>,
    pub(super) selected: Option<String>,
    pub(super) title: TextEdit,
    pub(super) ring: bool,
}

impl AppState {
    fn open_manual_report(&mut self, board: &str, captured: bool, tx: &mut Tx) {
        if !self.report_board_is_current(board)
            || !self.native_dashboard_selection.admits_query_history()
            || self.native_dashboard_selection.query_refresh.has_pending()
        {
            return;
        }
        let prepared = match if captured {
            self.desktop
                .prepare_native_dashboard_captured_query_add(board)
        } else {
            self.desktop.prepare_native_dashboard_report(board)
        } {
            Ok(p) => p,
            Err(_) => {
                let notice = if captured {
                    "dashboard.nativeCapturedReportUnavailable"
                } else {
                    "dashboard.nativeReportUnavailable"
                };
                self.native_dashboard_selection.widget_edit.feedback = Some((board.into(), notice));
                return;
            }
        };
        let widget_edit = &mut self.native_dashboard_selection.widget_edit;
        let Some(serial) = widget_edit.serial.checked_add(1) else {
            if captured {
                self.desktop
                    .release_native_dashboard_captured_query_add(prepared.lease_id);
            } else {
                self.desktop
                    .release_native_dashboard_report(prepared.lease_id);
            }
            return;
        };
        widget_edit.serial = serial;
        widget_edit.feedback = None;
        widget_edit.creation = Some(CreateDraft {
            board: board.into(),
            captured,
            lease: prepared.lease_id,
            choices: prepared.choices,
            selected: None,
            title: TextEdit::new(String::new()),
            ring: tx.by_keys() || tx.focus_visible(),
        });
        tx.focus(CREATE_INPUT, tx.by_keys());
    }

    pub(super) fn finish_manual_report(&mut self, serial: u64, save: bool, tx: &mut Tx) {
        let editor = &self.native_dashboard_selection.widget_edit;
        if editor.serial != serial {
            return;
        }
        let Some(draft) = editor.creation.as_ref() else {
            return;
        };
        let selected_board = self.report_board_is_current(&draft.board);
        if save
            && (draft.selected.is_none()
                || draft.title.preedit().is_some()
                || !valid_title(&draft.title.text))
        {
            return;
        }
        let editor = &mut self.native_dashboard_selection.widget_edit;
        let Some(draft) = editor.creation.take() else {
            return;
        };
        if save && selected_board {
            let selected = draft.selected.as_deref().unwrap_or_default();
            let result = if draft.captured {
                self.desktop.commit_native_dashboard_captured_query_add(
                    draft.lease,
                    selected,
                    &draft.title.text,
                )
            } else {
                self.desktop.commit_native_dashboard_report(
                    draft.lease,
                    selected,
                    &draft.title.text,
                )
            };
            let notice = if draft.captured {
                "dashboard.nativeCapturedReportUnavailable"
            } else {
                "dashboard.nativeReportUnavailable"
            };
            if result.is_err() {
                editor.feedback = Some((draft.board, notice));
            }
        } else if draft.captured {
            self.desktop
                .release_native_dashboard_captured_query_add(draft.lease);
        } else {
            self.desktop.release_native_dashboard_report(draft.lease);
        }
        if selected_board {
            tx.return_focus(
                if draft.captured { ADD_CAPTURE } else { ADD },
                draft.ring || tx.by_keys() || tx.focus_visible(),
            );
        }
    }
}

pub(in crate::views::dashboard) fn add_report(state: &AppState, board: &str, k: &Kit, stock: bool) -> Option<El> {
    let manual = state.desktop.supports_native_dashboard_report_create();
    let captured = state.desktop.supports_native_dashboard_captured_query_add();
    let pending = state.desktop.supports_native_dashboard_pending_query();
    if !(manual || captured || pending || stock) {
        return None;
    }
    let buttons = [
        (false, manual, ADD, "dashboard.nativeReportAdd"),
        (
            true,
            captured,
            ADD_CAPTURE,
            "dashboard.nativeCapturedReportAdd",
        ),
    ];
    let sql = stock.then(|| {
        let board = board.to_owned();
        let open = move |state: &mut AppState, _: &mut Tx| state.open_selected_sql_report(&board);
        let key = "dashboard-exact-add-sql";
        let button = button::regular(t("dashboard.newWidget"), ButtonVariant::Ghost)
            .disabled(state.dashboard_report_open);
        button::activated(button, k, key, open)
    });
    Some(
        col()
            .w_full()
            .min_h(180.0)
            .center()
            .gap(8.0)
            .border(1.0, k.c.border_base)
            .children(sql)
            .children(
                buttons
                    .into_iter()
                    .filter_map(|(from_capture, available, key, label)| {
                        if !available {
                            return None;
                        }
                        let board = board.to_owned();
                        let activate = move |state: &mut AppState, tx: &mut Tx| {
                            state.open_manual_report(&board, from_capture, tx)
                        };
                        let button = button::regular(t(label), ButtonVariant::Ghost);
                        Some(button::activated(button, k, key, activate))
                    }),
            )
            .children(pending.then(|| pending_button(board, None, k))),
    )
}
