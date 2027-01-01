//! Runtime transaction leases for ordinary, database-scoped Rune query tabs.
use std::{collections::HashMap, sync::Mutex};

use datazen::execution::application::ConnectionUseCases;
use datazen::connection::domain::NamespaceTarget;
use datazen::execution::application::orchestration::SessionTransactionOperation;
use datazen::execution::requests::SetSessionContextRequest;
use datazen::execution::{IdempotentOperation, SessionHandle, TransactionState};
use datazen::shared::id::EditorSessionId;
use datazen_ui_api::NativeQueryDatabase;

use super::{live_query_command, RuntimeConnectionUseCases};

#[derive(Clone, PartialEq)]
pub(super) struct Pin {
    pub(super) generation: u32,
    pub(super) target: NativeQueryDatabase,
    pub(super) handle: SessionHandle,
}

pub(super) struct Confirmation {
    pub(super) pin: Pin,
    pub(super) target: NativeQueryDatabase,
    pub(super) reply: std::sync::mpsc::Sender<bool>,
}

#[derive(Default)]
pub(super) struct Transactions(Mutex<HashMap<u32, Pin>>);

impl Transactions {
    pub(super) fn pin(&self, tab: u32) -> Option<Pin> {
        self.0.lock().ok()?.get(&tab).cloned()
    }

    pub(super) async fn for_query(
        &self,
        runtime: &RuntimeConnectionUseCases,
        tab: u32,
        generation: u32,
        target: &NativeQueryDatabase,
        sql: &str,
        auto_commit: bool,
    ) -> Result<Option<Pin>, String> {
        if let Some(pin) = self.pin(tab) {
            return if pin.generation == generation && &pin.target == target {
                Ok(Some(pin))
            } else {
                Err("The editor transaction belongs to another database session.".into())
            };
        }
        let analysis = datazen_ui_api::analyze_transaction_sql(sql);
        if analysis.begin_count == 0 && auto_commit {
            return Ok(None);
        }
        let editor = EditorSessionId::new(format!("native-{generation}-{tab}"));
        let handle = live_query_command::open_for_editor(runtime, target, editor)
            .await
            .map_err(|_| "The editor transaction session could not be opened.")?;
        if analysis.begin_count == 0 {
            let ctx = crate::host_request_context();
            if runtime
                .session_transaction(
                    ctx,
                    handle.db_session_id.as_str(),
                    SessionTransactionOperation::Begin,
                )
                .await
                .is_err()
            {
                live_query_command::close_result_session(runtime, handle).await;
                return Err(
                    "The autocommit-disabled query transaction could not be started.".into(),
                );
            }
        }
        let pin = Pin {
            generation,
            target: target.clone(),
            handle,
        };
        self.0
            .lock()
            .map_err(|_| "The editor transaction session is unavailable.")?
            .insert(tab, pin.clone());
        Ok(Some(pin))
    }

    pub(super) async fn after_query(
        &self,
        runtime: &RuntimeConnectionUseCases,
        tab: u32,
        pin: &Pin,
        sql: &str,
        succeeded: bool,
    ) {
        // The session view can lag a just-accepted BEGIN. Keep the lease when
        // that exact request opened a transaction, and keep it after failures
        // so an aborted server session can still be explicitly rolled back.
        if !succeeded || datazen_ui_api::analyze_transaction_sql(sql).has_unclosed_begin {
            return;
        }
        let ctx = crate::host_request_context();
        if runtime
            .get_session(ctx, pin.handle.clone())
            .await
            .is_ok_and(|view| {
                matches!(
                    view.observed_context.transaction_state,
                    TransactionState::None | TransactionState::Unsupported
                )
            })
        {
            self.release(runtime, tab).await;
        }
    }

    pub(super) async fn rollback(
        &self,
        runtime: &RuntimeConnectionUseCases,
        tab: u32,
        pin: Pin,
    ) -> bool {
        if self.pin(tab).as_ref() != Some(&pin) {
            return false;
        }
        let ctx = crate::host_request_context();
        if runtime
            .session_transaction(
                ctx,
                pin.handle.db_session_id.as_str(),
                SessionTransactionOperation::Rollback,
            )
            .await
            .is_err()
            || self.pin(tab).as_ref() != Some(&pin)
        {
            return false;
        }
        self.release(runtime, tab).await;
        true
    }

    pub(super) async fn switch(
        &self,
        runtime: &RuntimeConnectionUseCases,
        tab: u32,
        pin: Pin,
        target: NativeQueryDatabase,
    ) -> bool {
        if self.pin(tab).as_ref() != Some(&pin) {
            return false;
        }
        let ctx = crate::host_request_context();
        if runtime
            .session_transaction(
                ctx,
                pin.handle.db_session_id.as_str(),
                SessionTransactionOperation::Rollback,
            )
            .await
            .is_err()
        {
            return false;
        }
        // Confirm the new context through the same revision check as React.
        // Outside transactions Rune opens per-command resources, so retire
        // both handles before publishing the verified selection.
        let switched = async {
            let view = runtime.get_session(ctx, pin.handle.clone()).await?;
            let token = runtime
                .issue_submission_token(
                    ctx,
                    IdempotentOperation::SetSessionContext,
                    Some(&pin.handle),
                )
                .await?;
            runtime
                .set_session_context(
                    ctx,
                    SetSessionContextRequest::new(
                        pin.handle.clone(),
                        view.context_revision,
                        NamespaceTarget::database(target.database.clone()),
                        token.idempotency_key,
                    ),
                )
                .await
        }
        .await;
        self.release(runtime, tab).await;
        match switched {
            Ok(receipt) => {
                let selected = &receipt.session.observed_context.namespace.database;
                let verified = selected.as_ref() == Some(&target.database);
                live_query_command::close_result_session(runtime, receipt.session.handle).await;
                verified
            }
            Err(_) => false,
        }
    }

    pub(super) async fn release(&self, runtime: &RuntimeConnectionUseCases, tab: u32) {
        let pin = self.0.lock().ok().and_then(|mut pins| pins.remove(&tab));
        if let Some(pin) = pin {
            live_query_command::close_result_session(runtime, pin.handle).await;
        }
    }

    pub(super) async fn prune(&self, runtime: &RuntimeConnectionUseCases, generation: Option<u32>) {
        let stale = self
            .0
            .lock()
            .map(|pins| {
                pins.iter()
                    .filter_map(|(&tab, pin)| (Some(pin.generation) != generation).then_some(tab))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for tab in stale {
            self.release(runtime, tab).await;
        }
    }
}
