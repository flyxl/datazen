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
mod tests;
