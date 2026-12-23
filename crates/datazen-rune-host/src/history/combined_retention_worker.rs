//! Same actor, two independent histories and never two concurrent file leases.
use super::{query_retention_error, FileQueryHistory, QueryRetentionReview};
use crate::workflow_run_history::{
    retention_error, FileWorkflowRunHistory, WorkflowRetentionReview,
};
use datazen_ui_api::native_combined_retention::{
    Choice, Error, Nonce, Outcome, Owner, Request, ScopeResult,
};
use datazen_ui_api::native_query_retention::Surface;
use std::time::{Duration, Instant};

pub(crate) type Result = std::result::Result<Outcome, Error>;
pub(crate) type Reply = std::sync::mpsc::Sender<Result>;
const LIFETIME: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct Controller {
    ticket: Option<Ticket>,
}

struct Ticket {
    owner: Owner,
    nonce: Nonce,
    started: Instant,
    query: QueryRetentionReview,
    workflow: WorkflowRetentionReview,
}

impl Ticket {
    fn verify_both(&self) -> std::result::Result<(), Error> {
        if self
            .query
            .directory_identity()
            .map_err(query_retention_error)?
            != self
                .workflow
                .directory_identity()
                .map_err(retention_error)?
        {
            return Err(Error::Stale);
        }
        self.workflow.verify_current().map_err(retention_error)?;
        self.query.verify_current().map_err(query_retention_error)
    }
}

impl Controller {
    pub(crate) fn handle(
        &mut self,
        query: &FileQueryHistory,
        workflow: &FileWorkflowRunHistory,
        owner: Owner,
        request: Request,
    ) -> Result {
        if owner.surface != Surface::Settings {
            return Err(Error::Invalid);
        }
        if self
            .ticket
            .as_ref()
            .is_some_and(|ticket| ticket.started.elapsed() >= LIFETIME)
        {
            self.ticket = None;
        }
        match request {
            Request::Review { choice } => {
                if self.ticket.is_some() {
                    return Err(Error::Busy);
                }
                let cutoff = match choice {
                    Choice::Days(days @ 1..=365) => Some(
                        chrono::Utc::now()
                            .checked_sub_signed(chrono::Duration::days(i64::from(days)))
                            .ok_or(Error::Invalid)?,
                    ),
                    Choice::Days(_) => return Err(Error::Invalid),
                    Choice::ClearAll => None,
                };
                let query = query
                    .preview_query_retention(cutoff)
                    .map_err(query_retention_error)?;
                let workflow = workflow
                    .preview_retention(cutoff)
                    .map_err(retention_error)?;
                let (query_count, workflow_count) = (query.count(), workflow.count() as u64);
                let nonce = Nonce::from_host_bytes(*uuid::Uuid::new_v4().as_bytes());
                let ticket = Ticket {
                    owner,
                    nonce: nonce.clone(),
                    started: Instant::now(),
                    query,
                    workflow,
                };
                ticket.verify_both()?;
                let nonce = if query_count != 0 || workflow_count != 0 {
                    self.ticket = Some(ticket);
                    Some(nonce)
                } else {
                    None
                };
                Ok(Outcome::Reviewed {
                    nonce,
                    cutoff_utc: cutoff.map(|time| time.to_rfc3339()),
                    query_count,
                    workflow_count,
                })
            }
            Request::Confirm { nonce } => {
                if !self.matches(owner, Some(&nonce)) {
                    return Err(Error::Stale);
                }
                let ticket = self.ticket.take().ok_or(Error::Stale)?;
                ticket.verify_both()?; // both preflight read-only; not a cross-file atomic guarantee
                let query_result = if ticket.query.count() == 0 {
                    ticket
                        .query
                        .verify_current()
                        .map(|()| 0)
                        .map_err(query_retention_error)
                } else {
                    query
                        .commit_query_retention(ticket.query)
                        .map_err(query_retention_error)
                };
                let query_count = match query_result {
                    Ok(count) => count,
                    Err(error) => {
                        return Ok(Outcome::Completed {
                            query: ScopeResult::Failed(error),
                            workflow: ScopeResult::NotAttempted,
                        });
                    }
                };
                let workflow_result = if ticket.workflow.count() == 0 {
                    ticket
                        .workflow
                        .verify_current()
                        .map(|()| 0)
                        .map_err(retention_error)
                } else {
                    workflow
                        .commit_retention(ticket.workflow)
                        .map(|count| count as u64)
                        .map_err(retention_error)
                };
                Ok(Outcome::Completed {
                    query: ScopeResult::Committed(query_count),
                    workflow: match workflow_result {
                        Ok(count) => ScopeResult::Committed(count),
                        Err(error) => ScopeResult::Failed(error),
                    },
                })
            }
            Request::Cancel { nonce } => {
                if !self.matches(owner, nonce.as_ref()) {
                    return Err(Error::Stale);
                }
                self.ticket = None;
                Ok(Outcome::Canceled)
            }
        }
    }

    fn matches(&self, owner: Owner, nonce: Option<&Nonce>) -> bool {
        self.ticket.as_ref().is_some_and(|ticket| {
            ticket.owner == owner && nonce.is_none_or(|nonce| nonce == &ticket.nonce)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen::history::{QueryHistoryEntry, QueryHistoryRepository};
    use std::{fs, os::unix::fs::OpenOptionsExt};

    #[test]
    fn faults_after_review_report_real_scope_counts_and_never_retry() {
        let root = tempfile::tempdir().unwrap();
        let query_path = root.path().join("query-history.json");
        let flow_path = root.path().join("workflow-run-history.json");
        let definitions = root.path().join("workflows.json");
        fs::write(&definitions, b"untouched").unwrap();
        let query = FileQueryHistory::open(&query_path).unwrap();
        futures_executor::block_on(query.add(QueryHistoryEntry {
            id: "q".into(),
            connection_id: "owned".into(),
            database: "main".into(),
            schema: None,
            sql: "SELECT 1".into(),
            executed_at: chrono::DateTime::from_timestamp(0, 0).unwrap(),
            execution_time_ms: 0,
            rows_affected: None,
            success: true,
            error_message: None,
        }))
        .unwrap();
        let fixture = br#"[{"id":"w","workflowId":"owned","workflowName":"Original","variables":{},"result":{"success":true,"finalOutput":"","steps":[],"totalTimeMs":1},"createdAt":"2020-04-01T00:00:00Z"}]"#;
        fs::write(&flow_path, fixture).unwrap();
        let workflow = FileWorkflowRunHistory::open(&flow_path);
        let old_query = fs::read(&query_path).unwrap();
        let owner = Owner {
            surface: Surface::Settings,
            epoch: 1,
            operation_serial: 4,
        };
        let mut controller = Controller::default();
        let wrong_surface = Owner {
            surface: Surface::GlobalHistory,
            ..owner
        };
        assert_eq!(
            controller.handle(
                &query,
                &workflow,
                wrong_surface,
                Request::Review {
                    choice: Choice::ClearAll
                }
            ),
            Err(Error::Invalid)
        );
        let review = |controller: &mut Controller| match controller
            .handle(
                &query,
                &workflow,
                owner,
                Request::Review {
                    choice: Choice::ClearAll,
                },
            )
            .unwrap()
        {
            Outcome::Reviewed {
                nonce: Some(nonce),
                cutoff_utc: None,
                query_count: 1,
                workflow_count: 1,
            } => nonce,
            _ => panic!("two genuine candidates"),
        };

        let first = review(&mut controller);
        let changed = String::from_utf8(fixture.to_vec())
            .unwrap()
            .replace("Original", "Changed");
        fs::write(&flow_path, &changed).unwrap();
        assert_eq!(
            controller.handle(&query, &workflow, owner, Request::Confirm { nonce: first }),
            Err(Error::Stale)
        );
        assert_eq!(fs::read(&query_path).unwrap(), old_query);
        assert_eq!(fs::read_to_string(&flow_path).unwrap(), changed);
        assert!(!flow_path.with_added_extension("lock").exists());

        let second = review(&mut controller);
        let lock = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(flow_path.with_added_extension("lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert_eq!(
            controller.handle(
                &query,
                &workflow,
                owner,
                Request::Confirm {
                    nonce: second.clone()
                }
            ),
            Ok(Outcome::Completed {
                query: ScopeResult::Committed(1),
                workflow: ScopeResult::Failed(Error::Busy)
            })
        );
        assert_eq!(
            controller.handle(&query, &workflow, owner, Request::Confirm { nonce: second }),
            Err(Error::Stale)
        );
        assert_eq!(fs::read(&query_path).unwrap(), b"[]");
        assert_eq!(fs::read_to_string(&flow_path).unwrap(), changed);
        assert_eq!(fs::read(&definitions).unwrap(), b"untouched");
    }
}
