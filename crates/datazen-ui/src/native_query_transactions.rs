//! Native Query editor transaction decisions backed by the editor's pinned
//! runtime session. The dialogs reuse the shared React-port components.

use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
};

use rune::{El, Tx};

use crate::{
    query_editor_tabs::{execution_ask::AskOwner, QueryEditorViewport},
    state_def::AppState,
    types::Section,
    views::query::query_transaction_modals::{
        self, QueryTransactionHostPort, QueryTransactionModalAction as Action,
        QueryTransactionModalsVm,
    },
};

struct UnclosedRequest {
    viewport: QueryEditorViewport,
    editor_tab: u32,
    generation: u32,
    editor_identity: Rc<()>,
    revision: u64,
    selection: crate::sql_editor::Selection,
    target: datazen_ui_api::NativeQueryDatabase,
    sql: String,
    ask_owner: Option<AskOwner>,
}

impl UnclosedRequest {
    fn current(&self, state: &AppState) -> bool {
        self.viewport.owns_current_query(state)
            && state
                .tabs
                .selected()
                .is_some_and(|tab| tab.id == self.editor_tab)
            && state.query_generation == self.generation
            && state.query_loading.is_none()
            && state.native_query.is_none()
            && state.query_database_target().as_ref() == Some(&self.target)
            && Rc::ptr_eq(state.sql.query_document_stamp().0, &self.editor_identity)
            && state.sql.query_document_stamp().1 == self.revision
            && state.sql.selection() == &self.selection
            && self
                .ask_owner
                .as_ref()
                .is_none_or(|owner| state.query_ask_owner().as_ref() == Some(owner))
    }
}

struct AbortedRequest {
    workspace: Rc<()>,
    editor_tab: u32,
    target: datazen_ui_api::NativeQueryDatabase,
    detail: String,
}

impl AbortedRequest {
    fn context_current(&self, state: &AppState) -> bool {
        Rc::ptr_eq(&self.workspace, &state.query_editor_tabs.tab_session)
            && state.desktop_connection.as_deref() == Some(self.target.connection_id.as_str())
            && state
                .tabs
                .tabs()
                .iter()
                .any(|tab| tab.id == self.editor_tab && tab.kind == datazen_ui_api::TabKind::Query)
    }

    fn owner_exists(&self, state: &AppState) -> bool {
        self.context_current(state)
            && state
                .desktop
                .native_query_transaction_open(self.editor_tab, &self.target)
    }

    fn editor_visible(&self, state: &AppState) -> bool {
        self.context_current(state)
            && state.active == Section::Workspace
            && state.native_kv.is_none()
            && state.query_editor_matches_connection()
            && state
                .tabs
                .selected()
                .is_some_and(|tab| tab.id == self.editor_tab)
            && state.query_database_target().as_ref() == Some(&self.target)
    }

    fn visible(&self, state: &AppState) -> bool {
        self.owner_exists(state) && self.editor_visible(state)
    }
}

#[derive(Default)]
pub(crate) struct NativeQueryTransactions {
    unclosed: Option<(Rc<()>, UnclosedRequest)>,
    aborted: Option<(Rc<()>, AbortedRequest)>,
    rollback: Option<Receiver<bool>>,
}

impl NativeQueryTransactions {
    pub(crate) fn blocks_execution(&self, state: &AppState) -> bool {
        self.unclosed
            .as_ref()
            .is_some_and(|(_, request)| request.current(state))
            || self
                .aborted
                .as_ref()
                .is_some_and(|(_, request)| request.visible(state))
    }
}

impl AppState {
    pub(crate) fn selected_query_transaction_open(&self) -> bool {
        if !self.desktop.supports_native_query_transactions() {
            return false;
        }
        let Some(tab) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == datazen_ui_api::TabKind::Query)
            .map(|tab| tab.id)
        else {
            return false;
        };
        self.query_database_target()
            .or_else(|| self.desktop.native_from_catalog_target())
            .is_some_and(|target| self.desktop.native_query_transaction_open(tab, &target))
    }

    pub(crate) fn query_transaction(&mut self, action: &str) {
        if !self.desktop.supports_native_query_transactions() {
            self.query_action_notice(format!("{action} is not available in this host"));
            return;
        }
        if self.query_loading.is_some() || self.native_query.is_some() {
            self.query_action_notice("A query is still running.");
            return;
        }
        let Some(tab) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == datazen_ui_api::TabKind::Query)
            .map(|tab| tab.id)
        else {
            self.query_action_notice("Select a query tab first.");
            return;
        };
        if !self.query_editor_matches_connection() {
            self.query_action_notice("The query tab is no longer attached to this connection.");
            return;
        }
        let Some(target) = self
            .query_database_target()
            .or_else(|| self.desktop.native_from_catalog_target())
        else {
            self.query_action_notice("The current query database is unavailable.");
            return;
        };
        let transaction_open = self.desktop.native_query_transaction_open(tab, &target);
        let sql = match action {
            "Begin transaction" if !transaction_open => "BEGIN;",
            "Commit" if transaction_open => "COMMIT;",
            "Rollback" if transaction_open => "ROLLBACK;",
            "Begin transaction" => {
                self.query_action_notice("A transaction is already active in this query tab.");
                return;
            }
            "Commit" | "Rollback" => {
                self.query_action_notice("There is no active transaction in this query tab.");
                return;
            }
            _ => {
                self.query_action_notice("Unknown query transaction action.");
                return;
            }
        };
        self.issue_prepared_query(tab, sql.to_owned(), None, None);
    }

    /// Hold an exact native query request for the shared unclosed-transaction
    /// dialog. SQLite's stricter query review remains the authority for that
    /// engine; the Native host's persistent session path covers other drivers.
    pub(crate) fn defer_unclosed_native_transaction(
        &mut self,
        editor_tab: u32,
        sql: String,
        ask_owner: Option<AskOwner>,
    ) -> bool {
        if !self.desktop.supports_native_query_stop()
            || !datazen_ui_api::analyze_transaction_sql(&sql).has_unclosed_begin
            || self.native_query_transactions.blocks_execution(self)
        {
            return false;
        }
        let Some(viewport) = self.query_editor_viewport() else {
            return false;
        };
        let Some(target) = ask_owner
            .as_ref()
            .map(|owner| owner.target.clone())
            .or_else(|| self.query_database_target())
        else {
            return false;
        };
        let (identity, revision) = self.sql.query_document_stamp();
        let request = UnclosedRequest {
            viewport,
            editor_tab,
            generation: self.query_generation,
            editor_identity: Rc::clone(identity),
            revision,
            selection: self.sql.selection().clone(),
            target,
            sql,
            ask_owner,
        };
        if !request.current(self) {
            return false;
        }
        self.native_query_transactions.unclosed = Some((Rc::new(()), request));
        true
    }

    /// Stage recovery while an editor transaction remains pinned after a query
    /// failure. This matches React's prompt when the failed request still owns
    /// the transaction, including the first server error that marks it aborted.
    pub(crate) fn stage_native_aborted_transaction(
        &mut self,
        editor_tab: u32,
        target: datazen_ui_api::NativeQueryDatabase,
        detail: String,
    ) {
        if !self
            .desktop
            .native_query_transaction_open(editor_tab, &target)
        {
            return;
        }
        self.native_query_transactions.aborted = Some((
            Rc::new(()),
            AbortedRequest {
                workspace: Rc::clone(&self.query_editor_tabs.tab_session),
                editor_tab,
                target,
                detail,
            },
        ));
    }

    fn restore_query_transaction_focus(&mut self, tx: &mut Tx) {
        self.result_focused = false;
        self.sql.focus();
        tx.focus("sql-editor-scroll", false);
    }

    fn handle_transaction_modal_action(&mut self, token: &Rc<()>, action: Action, tx: &mut Tx) {
        if let Some((current, request)) = self.native_query_transactions.unclosed.as_ref() {
            if Rc::ptr_eq(current, token) {
                if !request.current(self) {
                    self.native_query_transactions.unclosed = None;
                    return;
                }
                let request = self
                    .native_query_transactions
                    .unclosed
                    .take()
                    .map(|(_, r)| r);
                if let Some(request) = request {
                    if action == Action::ConfirmUnclosed {
                        self.issue_prepared_query(
                            request.editor_tab,
                            request.sql,
                            request.ask_owner,
                            None,
                        );
                    }
                    self.restore_query_transaction_focus(tx);
                }
                return;
            }
        }

        let Some((current, request)) = self.native_query_transactions.aborted.as_ref() else {
            return;
        };
        if !Rc::ptr_eq(current, token) || !request.visible(self) {
            return;
        }
        match action {
            Action::AbortedSkip => {
                if self.native_query_transactions.rollback.is_none() {
                    self.native_query_transactions.aborted = None;
                    self.restore_query_transaction_focus(tx);
                }
            }
            Action::AbortedRollback => {
                if self.native_query_transactions.rollback.is_some() {
                    return;
                }
                match self
                    .desktop
                    .rollback_native_query_transaction(request.editor_tab, &request.target)
                {
                    Some(reply) => {
                        self.native_query_transactions.rollback = Some(reply);
                        tx.wake_after(std::time::Duration::from_millis(25));
                    }
                    None => {
                        if let Some((_, request)) = self.native_query_transactions.aborted.as_mut()
                        {
                            request.detail = "Unable to roll back the transaction.".into();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn poll_native_query_transactions(&mut self, tx: &mut Tx) -> bool {
        let mut dirty = false;
        if self
            .native_query_transactions
            .unclosed
            .as_ref()
            .is_some_and(|(_, request)| !request.current(self))
        {
            self.native_query_transactions.unclosed = None;
            dirty = true;
        }
        if self
            .native_query_transactions
            .aborted
            .as_ref()
            .is_some_and(|(_, request)| {
                self.native_query_transactions.rollback.is_none() && !request.owner_exists(self)
            })
        {
            self.native_query_transactions.aborted = None;
            self.native_query_transactions.rollback = None;
            dirty = true;
        }
        if let Some(reply) = self.native_query_transactions.rollback.as_ref() {
            match reply.try_recv() {
                Err(TryRecvError::Empty) => tx.wake_after(std::time::Duration::from_millis(25)),
                result => {
                    let restore_focus = self
                        .native_query_transactions
                        .aborted
                        .as_ref()
                        .is_some_and(|(_, request)| request.editor_visible(self));
                    self.native_query_transactions.rollback = None;
                    if matches!(result, Ok(true)) {
                        self.native_query_transactions.aborted = None;
                        if restore_focus {
                            self.restore_query_transaction_focus(tx);
                        }
                    } else if let Some((_, request)) =
                        self.native_query_transactions.aborted.as_mut()
                    {
                        request.detail = "Unable to roll back the transaction.".into();
                    }
                    dirty = true;
                }
            }
        }
        dirty
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let unclosed = state
        .native_query_transactions
        .unclosed
        .as_ref()
        .filter(|(_, request)| request.current(state));
    let aborted = state
        .native_query_transactions
        .aborted
        .as_ref()
        .filter(|(_, request)| request.visible(state));
    if unclosed.is_none() && aborted.is_none() {
        return;
    }
    let vm = QueryTransactionModalsVm {
        tx_unclosed_open: unclosed.is_some(),
        tx_aborted_open: aborted.is_some(),
        tx_aborted_detail: aborted.map(|(_, request)| request.detail.clone()),
        tx_busy: state.native_query_transactions.rollback.is_some(),
    };
    let token = unclosed
        .map(|(token, _)| Rc::clone(token))
        .or_else(|| aborted.map(|(token, _)| Rc::clone(token)));
    let Some(token) = token else {
        return;
    };
    let host = QueryTransactionHostPort {
        on_action: None,
        favorite_name_edit: None,
    };
    query_transaction_modals::build_live(
        &vm,
        None,
        &host,
        dark,
        layer,
        Some(Rc::new(move |s: &mut AppState, action, tx| {
            s.handle_transaction_modal_action(&token, action, tx);
        })),
    );
}
