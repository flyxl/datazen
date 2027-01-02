//! Reviewed local clear: exact opener/nonce, cancellation and delivery ownership.
use super::{ClearFlight, ClearStage, GlobalQueryHistoryState};
use crate::state_def::AppState;
use datazen_ui_api::native_query_retention::{Choice, Nonce, Outcome, Owner, Request, Surface};
use rune::Tx;

impl GlobalQueryHistoryState {
    pub(super) fn matches_clear_opener(&self, epoch: u64, serial: u64) -> bool {
        self.vm.open
            && self.vm.open_epoch == epoch
            && self.clear_serial == serial
            && self.clear.is_none()
    }

    pub(super) fn matches_clear_review(&self, owner: Owner, nonce: &Nonce) -> bool {
        self.vm.open
            && self.vm.confirm_clear
            && self.vm.open_epoch == owner.epoch
            && self.clear.as_ref().is_some_and(|f| {
                !f.abandoned
                    && f.owner == owner
                    && matches!(&f.stage, ClearStage::Reviewed(current) if current == nonce)
            })
    }
}

impl AppState {
    pub(super) fn start_global_history_clear(&mut self, painted_epoch: u64, painted_serial: u64) {
        if !self.global_query_history_active()
            || !self.desktop.supports_global_query_history_clear()
            || self.global_query_history.clear.is_some()
            || !self
                .global_query_history
                .matches_clear_opener(painted_epoch, painted_serial)
        {
            return;
        }
        let h = &mut self.global_query_history;
        h.picking = None; // A newly reviewed clear supersedes any unanswered export picker.
        h.clear_serial = h.clear_serial.wrapping_add(1);
        let owner = Owner {
            surface: Surface::GlobalHistory,
            epoch: h.vm.open_epoch,
            operation_serial: h.clear_serial,
        };
        h.vm.notice = None;
        h.vm.notice_key = None;
        h.vm.exported_count = None;
        let request = Request::Review {
            choice: Choice::ClearAll,
        };
        if self
            .desktop
            .begin_native_query_retention(owner, request)
            .is_ok()
        {
            h.clear = Some(ClearFlight {
                owner,
                stage: ClearStage::Reviewing,
                abandoned: false,
            });
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    pub(super) fn confirm_global_history_clear(&mut self, owner: Owner, painted_nonce: &Nonce, tx: &mut Tx) {
        if !self.global_query_history_active() {
            return;
        }
        let h = &mut self.global_query_history;
        if !h.matches_clear_review(owner, painted_nonce) {
            return;
        }
        let Some(f) = h.clear.as_mut() else {
            return;
        };
        if self
            .desktop
            .begin_native_query_retention(
                f.owner,
                Request::Confirm {
                    nonce: painted_nonce.clone(),
                },
            )
            .is_ok()
        {
            f.stage = ClearStage::Confirming;
            h.vm.confirm_clear = false;
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        } else {
            h.vm.notice_key = Some("query.historyLoadFailed");
        }
    }

    pub(super) fn cancel_painted_global_history_clear(&mut self, owner: Owner, nonce: &Nonce, tx: &mut Tx) {
        if self.global_query_history_active()
            && self.global_query_history.matches_clear_review(owner, nonce)
        {
            self.cancel_global_history_clear();
            tx.focus("history-filter-bar-search-field", tx.by_keys());
        }
    }

    pub(super) fn cancel_global_history_clear(&mut self) {
        let h = &mut self.global_query_history;
        h.vm.confirm_clear = false;
        let Some(f) = h.clear.as_mut() else {
            return;
        };
        f.abandoned = true;
        let nonce = match &f.stage {
            ClearStage::Reviewing => None,
            ClearStage::Reviewed(nonce) => Some(nonce.clone()),
            ClearStage::Confirming | ClearStage::Canceling => return,
        };
        if self
            .desktop
            .begin_native_query_retention(f.owner, Request::Cancel { nonce })
            .is_ok()
        {
            f.stage = ClearStage::Canceling;
        }
    }

    pub(super) fn poll_global_history_clear(&mut self) -> bool {
        if self
            .global_query_history
            .clear
            .as_ref()
            .is_some_and(|f| f.abandoned && matches!(f.stage, ClearStage::Reviewed(_)))
        {
            self.cancel_global_history_clear();
        }
        let Some(delivery) = self
            .desktop
            .poll_native_query_retention(Surface::GlobalHistory)
        else {
            return false;
        };
        let active = self.global_query_history_active();
        let h = &mut self.global_query_history;
        if !h.clear.as_ref().is_some_and(|f| f.owner == delivery.owner) {
            return false;
        }
        let mut f = h
            .clear
            .take()
            .expect("matched exact Global History receipt");
        let visible = active && h.vm.open_epoch == f.owner.epoch && !f.abandoned;
        match (f.stage, delivery.result) {
            (
                ClearStage::Reviewing,
                Ok(Outcome::Reviewed {
                    nonce: Some(nonce),
                    cutoff_utc: None,
                    count,
                }),
            ) if count > 0 => {
                f.stage = ClearStage::Reviewed(nonce);
                f.abandoned |= !visible;
                h.vm.confirm_clear = visible;
                h.clear = Some(f);
                if !visible {
                    self.cancel_global_history_clear();
                }
            }
            (
                ClearStage::Reviewing,
                Ok(Outcome::Reviewed {
                    nonce: None,
                    cutoff_utc: None,
                    count: 0,
                }),
            ) if visible => {
                self.read_global_query_history();
            }
            (ClearStage::Confirming, Ok(Outcome::Committed { .. })) if active => {
                if visible {
                    h.vm.selected.clear();
                }
                // Exact old confirm already committed; refresh a reopened Global History
                // without replacing its query, focus, or open epoch.
                self.read_global_query_history();
            }
            (_, Err(_)) if visible => {
                h.vm.notice_key = Some("query.historyLoadFailed");
            }
            _ => {}
        }
        true
    }
}
