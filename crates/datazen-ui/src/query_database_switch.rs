use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use datazen_ui_api::{native_navigator_objects::Attachment, NativeQueryDatabase};
use rune::{El, Tx};

use crate::{i18n::t, ui::confirm_dialog::ConfirmDialog, AppState, Section};

const PICKER: &str = "query-context-database-trigger";
const DIALOG: &str = "query-panel-switch-tx-confirm";
const CLOSE: &str = "query-panel-switch-tx-confirm-close";

struct Request {
    tab: u32,
    attachment: Attachment,
    source: NativeQueryDatabase,
    database: String,
}

impl Request {
    fn current(&self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && state.desktop.native_navigator_objects_attachment().as_ref()
                == Some(&self.attachment)
            && state
                .query_database_selection()
                .is_some_and(|(tab, context)| {
                    tab == self.tab
                        && context.current == self.source
                        && context.choices.contains(&self.database)
                })
    }
}

#[derive(Default)]
pub(crate) struct DatabaseSwitch {
    review: Option<Rc<Request>>,
    rollback: Option<(Rc<Request>, Receiver<bool>)>,
    restore_focus: Option<Rc<Request>>,
}

impl DatabaseSwitch {
    pub(crate) fn busy(&self) -> bool {
        self.review.is_some() || self.rollback.is_some()
    }
}

impl AppState {
    pub(crate) fn choose_query_database(&mut self, expected_tab: u32, database: &str, tx: &mut Tx) {
        self.query.query_database_picker_tab = None;
        if self.query.query_database_switch.busy()
            || self.query.native_query.is_some()
            || self.query.query_loading.is_some()
        {
            return;
        }
        let Some((tab, context)) = self.query_database_selection() else {
            return;
        };
        if tab != expected_tab
            || context.current.database == database
            || !context.choices.iter().any(|choice| choice == database)
        {
            return;
        }
        self.cancel_paste_in();
        if !self
            .desktop
            .native_query_transaction_open(tab, &context.current)
        {
            self.apply_query_database(tab, context.current, database.to_owned());
            return;
        }
        let Some(attachment) = self.desktop.native_navigator_objects_attachment() else {
            return;
        };
        self.query.query_database_switch.review = Some(Rc::new(Request {
            tab,
            attachment,
            source: context.current,
            database: database.to_owned(),
        }));
        tx.focus(CLOSE, false);
    }

    fn apply_query_database(
        &mut self,
        tab: u32,
        mut target: NativeQueryDatabase,
        database: String,
    ) {
        self.cancel_paste_in();
        target.database = database;
        self.query.query_database_targets.insert(tab, target);
        self.sync_query_tool_target();
        self.query.active_editor.sql.clear_catalog_completion();
    }

    fn answer_query_database_switch(&mut self, request: &Rc<Request>, confirmed: bool) {
        let Some(pending) = self.query.query_database_switch.review.as_ref() else {
            return;
        };
        if !Rc::ptr_eq(pending, request) {
            return;
        }
        self.query.query_database_switch.review = None;
        if !request.current(self) {
            return;
        }
        self.query.query_database_switch.restore_focus = Some(Rc::clone(request));
        if confirmed {
            match self.desktop.rollback_native_query_for_switch(
                request.tab,
                &request.source,
                &request.database,
            ) {
                Some(reply) => {
                    self.query.query_database_switch.rollback = Some((Rc::clone(request), reply))
                }
                None => self.report_query_database_switch_failure(),
            }
        }
    }

    fn report_query_database_switch_failure(&mut self) {
        let message = crate::i18n::with_language(self.builtin_language(), || {
            t("query.session.switchFailed").replace("{message}", t("common.error"))
        });
        self.query_action_notice(message);
    }

    pub(crate) fn poll_query_database_switch(&mut self, tx: &mut Tx) -> bool {
        let mut dirty = false;
        if self
            .query.query_database_switch
            .review
            .as_ref()
            .is_some_and(|request| !request.current(self))
        {
            self.query.query_database_switch.review = None;
            dirty = true;
        }
        if let Some(request) = self.query.query_database_switch.restore_focus.take() {
            if request.current(self) {
                tx.focus(PICKER, false);
            }
        }
        if let Some((request, reply)) = self.query.query_database_switch.rollback.as_ref() {
            match reply.try_recv() {
                Err(TryRecvError::Empty) => tx.wake_after(Duration::from_millis(25)),
                result => {
                    let request = Rc::clone(request);
                    self.query.query_database_switch.rollback = None;
                    if request.current(self) {
                        if matches!(result, Ok(true)) {
                            self.apply_query_database(
                                request.tab,
                                request.source.clone(),
                                request.database.clone(),
                            );
                        } else {
                            self.report_query_database_switch_failure();
                        }
                    }
                    dirty = true;
                }
            }
        }
        dirty
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state
        .query.query_database_switch
        .review
        .as_ref()
        .filter(|request| request.current(state))
    else {
        return;
    };
    let confirm = Rc::clone(request);
    let cancel = Rc::clone(request);
    let message = t("query.session.transactionSwitchConfirm");
    ConfirmDialog::new(DIALOG, message, message)
        .desktop_warning_style()
        .on_confirm(move |state: &mut AppState| state.answer_query_database_switch(&confirm, true))
        .on_cancel(move |state: &mut AppState| state.answer_query_database_switch(&cancel, false))
        .build(dark, layer);
}
