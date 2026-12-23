//! Native table transaction controls backed by the live host's Runtime session.

use std::rc::Rc;

use datazen_ui_api::{native_table_transaction::Operation, AdapterDelivery, AdapterJob};

use crate::{
    state_def::AppState,
    views::{table_pending_changes_bar, table_status_banners},
};

#[derive(Default)]
pub(crate) struct NativeTableTransactionState {
    pub(crate) generation: u32,
    pub(crate) table: Option<String>,
    pub(crate) pending: Option<(u32, Operation)>,
    pub(crate) state: datazen_ui_api::native_table_transaction::State,
    pub(crate) lost: bool,
    pub(crate) error: Option<String>,
}

impl AppState {
    pub(crate) fn request_native_table_transaction(&mut self, table: &str, operation: Operation) {
        if !self.desktop.supports_native_table_transactions()
            || (self.grid.table_label() != table
                && !(operation == Operation::Refresh && self.table_read_error.is_some()))
            || !self
                .tabs
                .selected()
                .is_some_and(|tab| tab.kind == datazen_ui_api::TabKind::Table && tab.title == table)
        {
            return;
        }
        if operation == Operation::Refresh && self.native_table_transactions.pending.is_some() {
            return;
        }
        let generation = self
            .native_table_transactions
            .generation
            .wrapping_add(1)
            .max(1);
        if self.desktop.begin_job(AdapterJob::TableTransaction {
            generation,
            table: table.to_owned(),
            operation,
        }) {
            if operation == Operation::Refresh
                && self.native_table_transactions.table.as_deref() != Some(table)
            {
                self.native_table_transactions.state =
                    datazen_ui_api::native_table_transaction::State::None;
                self.native_table_transactions.lost = false;
                self.native_table_transactions.error = None;
            }
            self.native_table_transactions.generation = generation;
            self.native_table_transactions.table = Some(table.to_owned());
            self.native_table_transactions.pending = Some((generation, operation));
            if operation != Operation::Refresh {
                self.native_table_transactions.error = None;
            }
        }
    }

    pub(crate) fn deliver_native_table_transaction(
        &mut self,
        generation: u32,
        snapshot: datazen_ui_api::native_table_transaction::Snapshot,
    ) {
        let Some((current, operation)) = self.native_table_transactions.pending else {
            return;
        };
        if generation != current {
            return;
        }
        self.native_table_transactions.pending = None;
        self.native_table_transactions.state = snapshot.state;
        self.native_table_transactions.lost = snapshot.lost;
        self.native_table_transactions.error = snapshot.error;
        if self.native_table_transactions.error.is_none()
            && matches!(operation, Operation::Rollback | Operation::OpenNewSession)
        {
            self.reload_table_page();
        }
        if self.live_native_table_page()
            && self.tabs.selected().is_some_and(|tab| {
                self.native_table_transactions.table.as_deref() != Some(tab.title.as_str())
            })
        {
            if let Some(table) = self.tabs.selected().map(|tab| tab.title.clone()) {
                self.request_native_table_transaction(&table, Operation::Refresh);
            }
        }
    }

    pub(crate) fn native_table_transaction_action(
        &mut self,
        action: table_pending_changes_bar::PendingAction,
    ) {
        use table_pending_changes_bar::PendingAction as Action;
        match action {
            Action::Preview => self.request_cell_preview_unfocused(),
            Action::Commit => self.commit_staged_edits(),
            Action::Rollback => self.rollback_staged_edits(),
            Action::BeginTx => self.request_selected_table_transaction(Operation::Begin),
            Action::CommitTx => self.request_selected_table_transaction(Operation::Commit),
            Action::RollbackTx => self.request_selected_table_transaction(Operation::Rollback),
            Action::OpenNewSession => {
                self.request_selected_table_transaction(Operation::OpenNewSession)
            }
        }
    }

    fn request_selected_table_transaction(&mut self, operation: Operation) {
        let Some(table) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == datazen_ui_api::TabKind::Table)
            .map(|tab| tab.title.clone())
        else {
            return;
        };
        self.request_native_table_transaction(&table, operation);
    }
}

pub(crate) fn transaction_controls(state: &AppState, dark: bool) -> Option<rune::El> {
    if !state.live_native_table_page() {
        return None;
    }
    let snapshot_is_current =
        state.native_table_transactions.table.as_deref() == Some(state.grid.table_label());
    let vm = table_pending_changes_bar::TransactionControlsVm {
        is_editable: state.grid.read_only_reason().is_none(),
        loading: state.table_loading.is_some() || state.commit_loading.is_some(),
        in_tx: snapshot_is_current
            && matches!(
                state.native_table_transactions.state,
                datazen_ui_api::native_table_transaction::State::Active
                    | datazen_ui_api::native_table_transaction::State::Aborted
            ),
        tx_busy: snapshot_is_current && state.native_table_transactions.pending.is_some(),
        tx_lost: snapshot_is_current && state.native_table_transactions.lost,
        tx_error: if snapshot_is_current {
            state
                .native_table_transactions
                .error
                .clone()
                .unwrap_or_default()
        } else {
            String::new()
        },
    };
    let action =
        Rc::new(|state: &mut AppState, action| state.native_table_transaction_action(action));
    Some(table_pending_changes_bar::build_tx::<AppState>(
        &vm,
        Some(action),
        dark,
    ))
}

pub(crate) fn pending_changes(state: &AppState, dark: bool) -> Option<rune::El> {
    if !state.live_native_table_page() || state.grid.read_only_reason().is_some() {
        return None;
    }
    let batch = state.grid.commit_batch();
    let rows = batch
        .as_ref()
        .map_or(&[][..], |batch| batch.rows.as_slice());
    let delete_count = rows
        .iter()
        .filter(|row| row.delete_originals.is_some())
        .count();
    let update_count = rows
        .iter()
        .filter(|row| row.delete_originals.is_none())
        .count();
    let pending_count = delete_count + update_count;
    if pending_count == 0 {
        return None;
    }
    let dirty = state.grid.dirty_cells() as usize;
    let vm = table_pending_changes_bar::PendingChangesVm {
        pending_count,
        update_count,
        delete_count,
        insert_count: 0,
        counts: Some(table_pending_changes_bar::DirtyCountsVm {
            total_cells: dirty,
            cells_on_page: dirty,
        }),
        busy: state.commit_loading.is_some() || state.table_loading.is_some(),
    };
    let action =
        Rc::new(|state: &mut AppState, action| state.native_table_transaction_action(action));
    let commit = Rc::new(|state: &mut AppState, tx: &mut rune::Tx| {
        if state.grid.has_any_staged_row_deletion() {
            state.request_pending_table_commit(tx);
        } else {
            state.commit_staged_edits();
        }
    });
    Some(table_pending_changes_bar::build_pending_with_commit::<
        AppState,
    >(&vm, Some(action), Some(commit), dark))
}

pub(crate) fn commit_status(state: &AppState, dark: bool) -> Option<rune::El> {
    if !state.live_native_table_page() || state.table_commit_error.is_none() {
        return None;
    }
    let vm = table_status_banners::TableStatusBannersVm {
        error: state.table_commit_error.clone(),
        has_work: state.grid.dirty_cells() > 0,
        insert_notice: None,
    };
    let action = Rc::new(|state: &mut AppState, _| {
        state.table_commit_error = None;
        state.commit_staged_edits();
    });
    Some(table_status_banners::build::<AppState>(
        &vm,
        Some(action),
        dark,
    ))
}

pub(crate) fn deliver(state: &mut AppState, delivery: AdapterDelivery) -> bool {
    let AdapterDelivery::NativeTableTransaction {
        generation,
        snapshot,
    } = delivery
    else {
        return false;
    };
    state.deliver_native_table_transaction(generation, snapshot);
    true
}
