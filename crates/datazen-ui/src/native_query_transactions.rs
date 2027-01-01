//! Native Query editor transaction decisions backed by the editor's pinned
//! runtime session. The dialogs reuse the shared React-port components.

use std::{
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError},
};

use rune::{El, Tx};

use crate::{
    query_editor_tabs::{execution_ask::AskOwner, EditorSnapshot, OneShot, QueryEditorViewport},
    state_def::AppState,
    types::Section,
    views::query::query_transaction_modals::{
        self, QueryTransactionHostPort, QueryTransactionModalAction as Action,
        QueryTransactionModalsVm,
    },
};

/// Commands for the current SQL worksheet, independent of the table editor's session.
#[derive(Clone, Copy)]
pub(crate) enum TransactionCommand {
    Begin,
    Commit,
    Rollback,
}

struct UnclosedRequest {
    viewport: QueryEditorViewport,
    editor_tab: u32,
    generation: u32,
    editor: EditorSnapshot,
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
            && self.editor.matches(&state.sql)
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
                .get(self.editor_tab)
                .is_some_and(|tab| tab.kind == datazen_ui_api::TabKind::Query)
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
    unclosed: OneShot<UnclosedRequest>,
    aborted: OneShot<AbortedRequest>,
    rollback: Option<Receiver<bool>>,
}

impl NativeQueryTransactions {
    pub(crate) fn blocks_execution(&self, state: &AppState) -> bool {
        self.unclosed
            .current()
            .is_some_and(|(_, request)| request.current(state))
            || self
                .aborted
                .current()
                .is_some_and(|(_, request)| request.visible(state))
    }
}

impl AppState {
    pub(crate) fn selected_query_transaction_open(&self) -> bool {
        if !self.desktop.supports_native_query_transactions() {
            return false;
        }
        let Some(tab) = self.tabs.selected_query().map(|tab| tab.id) else {
            return false;
        };
        self.query_database_target()
            .or_else(|| self.desktop.native_from_catalog_target())
            .is_some_and(|target| self.desktop.native_query_transaction_open(tab, &target))
    }

    pub(crate) fn query_transaction(&mut self, command: TransactionCommand) {
        use TransactionCommand::*;
        let (action, sql) = match command {
            Begin => ("Begin transaction", "BEGIN;"),
            Commit => ("Commit", "COMMIT;"),
            Rollback => ("Rollback", "ROLLBACK;"),
        };
        if !self.desktop.supports_native_query_transactions() {
            self.query_action_notice(format!("{action} is not available in this host"));
            return;
        }
        if self.query_loading.is_some() || self.native_query.is_some() {
            self.query_action_notice("A query is still running.");
            return;
        }
        let Some(tab) = self.tabs.selected_query().map(|tab| tab.id) else {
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
        match (command, transaction_open) {
            (Begin, true) => {
                self.query_action_notice("A transaction is already active in this query tab.");
                return;
            }
            (Commit | Rollback, false) => {
                self.query_action_notice("There is no active transaction in this query tab.");
                return;
            }
            (Begin, false) | (Commit | Rollback, true) => {}
        }
        self.issue_prepared_query(tab, sql.to_owned(), None, None);
    }

    /// Hold an exact native query request for the shared unclosed-transaction
    /// dialog. Statements requiring canonical review use that route first.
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
        let request = UnclosedRequest {
            viewport,
            editor_tab,
            generation: self.query_generation,
            editor: EditorSnapshot::capture(&self.sql),
            target,
            sql,
            ask_owner,
        };
        if !request.current(self) {
            return false;
        }
        self.native_query_transactions.unclosed.arm(request);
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
        self.native_query_transactions.aborted.arm(AbortedRequest {
            workspace: Rc::clone(&self.query_editor_tabs.tab_session),
            editor_tab,
            target,
            detail,
        });
    }

    fn restore_query_transaction_focus(&mut self, tx: &mut Tx) {
        self.results.focused = false;
        self.sql.focus();
        tx.focus("sql-editor-scroll", false);
    }

    fn handle_transaction_modal_action(&mut self, token: &Rc<()>, action: Action, tx: &mut Tx) {
        if let Some(request) = self.native_query_transactions.unclosed.take(token) {
            if !request.current(self) {
                return;
            }
            if action == Action::ConfirmUnclosed {
                self.issue_prepared_query(request.editor_tab, request.sql, request.ask_owner, None);
            }
            self.restore_query_transaction_focus(tx);
            return;
        }

        let Some(request) = self.native_query_transactions.aborted.get(token) else {
            return;
        };
        if !request.visible(self) {
            return;
        }
        match action {
            Action::AbortedSkip => {
                if self.native_query_transactions.rollback.is_none() {
                    self.native_query_transactions.aborted.clear();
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
                        if let Some(request) = self.native_query_transactions.aborted.current_mut()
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
            .current()
            .is_some_and(|(_, request)| !request.current(self))
        {
            self.native_query_transactions.unclosed.clear();
            dirty = true;
        }
        if self
            .native_query_transactions
            .aborted
            .current()
            .is_some_and(|(_, request)| {
                self.native_query_transactions.rollback.is_none() && !request.owner_exists(self)
            })
        {
            self.native_query_transactions.aborted.clear();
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
                        .current()
                        .is_some_and(|(_, request)| request.editor_visible(self));
                    self.native_query_transactions.rollback = None;
                    if matches!(result, Ok(true)) {
                        self.native_query_transactions.aborted.clear();
                        if restore_focus {
                            self.restore_query_transaction_focus(tx);
                        }
                    } else if let Some(request) =
                        self.native_query_transactions.aborted.current_mut()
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
        .current()
        .filter(|(_, request)| request.current(state));
    let aborted = state
        .native_query_transactions
        .aborted
        .current()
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
    let host = QueryTransactionHostPort::default();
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
