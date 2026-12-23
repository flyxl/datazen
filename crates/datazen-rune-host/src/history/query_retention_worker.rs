//! Local Unix Query history cleanup. Only the host worker owns review data.
use super::{FileQueryHistory, QueryRetentionReview};
use datazen_ui_api::native_query_retention::{
    Choice, Error, Nonce, Outcome, Owner, Request, Surface,
};
use std::time::{Duration, Instant};

pub(crate) type Result = std::result::Result<Outcome, Error>;
pub(crate) type Reply = std::sync::mpsc::Sender<Result>;
const REVIEW_LIFETIME: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct Controller {
    ticket: Option<Ticket>,
}

struct Ticket {
    owner: Owner,
    nonce: Nonce,
    reviewed_at: Instant,
    review: QueryRetentionReview,
}

impl Controller {
    pub(crate) fn handle(
        &mut self,
        history: &FileQueryHistory,
        owner: Owner,
        request: Request,
    ) -> Result {
        if self
            .ticket
            .as_ref()
            .is_some_and(|ticket| ticket.reviewed_at.elapsed() >= REVIEW_LIFETIME)
        {
            self.ticket = None;
        }
        match request {
            Request::Review { choice } => {
                if owner.surface == Surface::GlobalHistory && choice != Choice::ClearAll {
                    return Err(Error::Invalid);
                }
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
                let review = history
                    .preview_query_retention(cutoff)
                    .map_err(super::query_retention_error)?;
                let count = review.count();
                let cutoff_utc = review.cutoff().map(|time| time.to_rfc3339());
                let nonce = if count != 0 {
                    let nonce = Nonce::from_host_bytes(*uuid::Uuid::new_v4().as_bytes());
                    self.ticket = Some(Ticket {
                        owner,
                        nonce: nonce.clone(),
                        reviewed_at: Instant::now(),
                        review,
                    });
                    Some(nonce)
                } else {
                    None
                };
                Ok(Outcome::Reviewed {
                    nonce,
                    cutoff_utc,
                    count,
                })
            }
            Request::Confirm { nonce } => {
                if !self.matches(owner, Some(&nonce)) {
                    return Err(Error::Stale);
                }
                let ticket = self.ticket.take().ok_or(Error::Stale)?;
                let count = history
                    .commit_query_retention(ticket.review)
                    .map_err(super::query_retention_error)?;
                Ok(Outcome::Committed { count })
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

    #[test]
    fn global_scope_cannot_request_days_or_steal_a_settings_review() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("query-history.json");
        std::fs::write(&path, b"[]").unwrap();
        let history = FileQueryHistory::open(&path).unwrap();
        let mut controller = Controller::default();
        let settings = Owner {
            surface: Surface::Settings,
            epoch: 7,
            operation_serial: 1,
        };
        let global = Owner {
            surface: Surface::GlobalHistory,
            ..settings
        };
        assert_eq!(
            controller.handle(
                &history,
                global,
                Request::Review {
                    choice: Choice::Days(7)
                }
            ),
            Err(Error::Invalid)
        );
        let nonce = Nonce::from_host_bytes([1; 16]);
        let review = history.preview_query_retention(None).unwrap();
        controller.ticket = Some(Ticket {
            owner: settings,
            nonce: nonce.clone(),
            reviewed_at: Instant::now(),
            review,
        });
        assert_eq!(
            controller.handle(
                &history,
                global,
                Request::Confirm {
                    nonce: nonce.clone()
                }
            ),
            Err(Error::Stale)
        );
        assert_eq!(
            controller.handle(
                &history,
                global,
                Request::Cancel {
                    nonce: Some(nonce.clone())
                }
            ),
            Err(Error::Stale)
        );
        assert_eq!(
            controller.handle(
                &history,
                global,
                Request::Review {
                    choice: Choice::ClearAll
                }
            ),
            Err(Error::Busy)
        );
        assert!(matches!(
            controller.handle(&history, settings, Request::Cancel { nonce: Some(nonce) }),
            Ok(Outcome::Canceled)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
        assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 1);
    }

    #[test]
    fn invalid_day_bounds_do_not_review_or_mutate_the_owned_history() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("query-history.json");
        let original = b"[]";
        std::fs::write(&path, original).unwrap();
        let history = FileQueryHistory::open(&path).unwrap();
        let owner = Owner {
            surface: Surface::Settings,
            epoch: 1,
            operation_serial: 1,
        };
        let mut controller = Controller::default();
        for days in [0, 366] {
            assert_eq!(
                controller.handle(
                    &history,
                    owner,
                    Request::Review {
                        choice: Choice::Days(days)
                    }
                ),
                Err(Error::Invalid)
            );
            assert!(controller.ticket.is_none());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 1);
        }
        for days in [1, 365] {
            assert!(matches!(
                controller.handle(
                    &history,
                    owner,
                    Request::Review {
                        choice: Choice::Days(days)
                    }
                ),
                Ok(Outcome::Reviewed {
                    nonce: None,
                    cutoff_utc: Some(_),
                    count: 0
                })
            ));
        }
    }

    #[test]
    fn worker_rejects_wrong_owner_and_nonce_and_requires_new_review_after_expiry() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("query-history.json");
        let history = FileQueryHistory::open(&path).unwrap();
        futures_executor::block_on(history.add(QueryHistoryEntry {
            id: "owned".into(),
            connection_id: "fixture".into(),
            database: "main".into(),
            schema: None,
            sql: "SELECT 1".into(),
            executed_at: chrono::Utc::now() + chrono::Duration::days(1),
            execution_time_ms: 0,
            rows_affected: None,
            success: true,
            error_message: None,
        }))
        .unwrap();
        let original = std::fs::read(&path).unwrap();
        let owner = Owner {
            surface: Surface::Settings,
            epoch: 1,
            operation_serial: 2,
        };
        let other = Owner { epoch: 2, ..owner };
        let review = Request::Review {
            choice: Choice::ClearAll,
        };
        let mut controller = Controller::default();
        let Ok(Outcome::Reviewed {
            nonce: Some(nonce),
            cutoff_utc: None,
            count: 1,
        }) = controller.handle(&history, owner, review.clone())
        else {
            panic!("exact review");
        };
        assert_eq!(
            controller.handle(&history, other, Request::Cancel { nonce: None }),
            Err(Error::Stale)
        );
        assert_eq!(
            controller.handle(
                &history,
                other,
                Request::Confirm {
                    nonce: nonce.clone()
                }
            ),
            Err(Error::Stale)
        );
        let wrong = Nonce::from_host_bytes(*uuid::Uuid::new_v4().as_bytes());
        assert_eq!(
            controller.handle(&history, owner, Request::Cancel { nonce: Some(wrong) }),
            Err(Error::Stale)
        );
        let ticket = controller.ticket.as_mut().unwrap();
        ticket.reviewed_at -= REVIEW_LIFETIME;
        assert_eq!(
            controller.handle(
                &history,
                owner,
                Request::Confirm {
                    nonce: nonce.clone()
                }
            ),
            Err(Error::Stale)
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let Ok(Outcome::Reviewed {
            nonce: Some(fresh),
            count: 1,
            ..
        }) = controller.handle(&history, other, review)
        else {
            panic!("new exact review");
        };
        assert_eq!(
            controller.handle(
                &history,
                other,
                Request::Confirm {
                    nonce: fresh.clone()
                }
            ),
            Ok(Outcome::Committed { count: 1 })
        );
        assert_eq!(
            controller.handle(&history, other, Request::Confirm { nonce: fresh }),
            Err(Error::Stale)
        );
        let Ok(Outcome::Reviewed {
            nonce: None,
            cutoff_utc: Some(_),
            count: 0,
        }) = controller.handle(
            &history,
            owner,
            Request::Review {
                choice: Choice::Days(30),
            },
        )
        else {
            panic!("zero must not issue a nonce");
        };
    }
}
