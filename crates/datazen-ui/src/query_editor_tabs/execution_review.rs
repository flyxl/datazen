//! Native Current/Selection preflight. The host remains authoritative
//! for read-only/Safe Mode and validates the same attachment at admission.
use std::rc::Rc;

use datazen_ui_api::{
    assess_classified_execution_risk, classify_risk, ExecutionRiskMode, HardBlockReason,
    NativeQueryBlockReason, SqlRiskClassification, SqlRiskFindingType,
};
use rune::Tx;

use crate::database_types::{statement_review, StatementReview};

use super::{
    execution_ask::{self, AskOwner, Opener},
    EditorSnapshot, OneShot, QueryEditorViewport,
};
use crate::{i18n::t, AppState};

const DIALOG: &str = "query-dangerous-review";
const CLOSE: &str = "query-dangerous-review-close";
const CANCEL: &str = "query-dangerous-review-cancel";
const COPY: &str = "query-dangerous-review-copy";
const CONFIRM: &str = "query-dangerous-review-confirm";
const SAFE_NOTICE: &str = "query-safe-mode-result-message";
const SAFE_NOTICE_OK: &str = "query-safe-mode-result-message-ok";
const SAFE_NOTICE_X: &str = "query-safe-mode-result-message-close";
const SAFE_NOTICE_COPY: &str = "query-safe-mode-result-message-copy";
const SAFE_NOTICE_TEXT: &str = "query.editor.executionConfirm.blockedSafeMode";
const READ_ONLY_NOTICE_TEXT: &str = "query.editor.executionConfirm.blockedReadOnly";

pub(crate) struct ReviewOwner {
    owner: AskOwner,
    policy: &'static StatementReview,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Block,
    Issue,
    Review,
}

#[derive(Default)]
struct ReviewDisplay {
    high_risk: bool,
    proven_safe_mode_block: bool,
    findings: Vec<&'static str>,
}

fn evaluate(
    sql: &str,
    safe_mode: Option<bool>,
    confirm: Option<bool>,
) -> (Disposition, ReviewDisplay) {
    let assessment = classify_risk(sql);
    if assessment.statements.len() != 1
        || assessment.classification == SqlRiskClassification::Unknown
    {
        return (Disposition::Block, ReviewDisplay::default());
    }
    let mode = ExecutionRiskMode {
        // The live host alone enforces the actual read-only role. An omitted
        // role here cannot grant execution privileges.
        safe_mode: safe_mode.unwrap_or(true),
        confirm_dangerous: confirm != Some(false),
        ..ExecutionRiskMode::default()
    };
    let display = ReviewDisplay {
        high_risk: assessment.has_high_risk,
        proven_safe_mode_block: false,
        findings: assessment
            .findings
            .iter()
            .filter_map(|finding| {
                Some(match (finding.kind, finding.verb.as_str()) {
                    (SqlRiskFindingType::Drop, _) => "query.editor.executionConfirm.findingDrop",
                    (SqlRiskFindingType::Truncate, _) => {
                        "query.editor.executionConfirm.findingTruncate"
                    }
                    (SqlRiskFindingType::NoWhere, "UPDATE") => {
                        "query.editor.executionConfirm.findingUpdateNoWhere"
                    }
                    (SqlRiskFindingType::NoWhere, "DELETE") => {
                        "query.editor.executionConfirm.findingDeleteNoWhere"
                    }
                    _ => return None,
                })
            })
            .collect(),
    };
    let risk = assess_classified_execution_risk(assessment, mode);
    if risk.hard_blocked {
        (
            Disposition::Block,
            ReviewDisplay {
                // Unknown classification returned above. A fail-closed policy
                // fallback is not proof that the user enabled Safe Mode.
                proven_safe_mode_block: safe_mode == Some(true)
                    && risk.hard_block_reason == Some(HardBlockReason::SafeMode),
                ..ReviewDisplay::default()
            },
        )
    } else if risk.needs_confirm {
        (Disposition::Review, display)
    } else {
        (Disposition::Issue, ReviewDisplay::default())
    }
}

#[cfg(test)]
fn disposition(sql: &str, safe_mode: Option<bool>, confirm: Option<bool>) -> Disposition {
    evaluate(sql, safe_mode, confirm).0
}

/// Bind dialogs and receipts to the exact attachment, tab and editor
/// revision. This snapshot neither stores SQL nor authorizes a run.
struct EditorLease {
    viewport: QueryEditorViewport,
    owner: AskOwner,
    editor_tab: u32,
    generation: u32,
    editor: EditorSnapshot,
    opener: Opener,
}
impl EditorLease {
    fn capture(
        s: &AppState,
        owner: AskOwner,
        editor_tab: u32,
        generation: u32,
        opener: Opener,
    ) -> Option<Self> {
        let viewport = s.query_editor_viewport()?;
        Some(Self {
            viewport,
            owner,
            editor_tab,
            generation,
            editor: EditorSnapshot::capture(&s.sql),
            opener,
        })
    }
    fn same_focus_owner(&self, s: &AppState) -> bool {
        self.viewport.owns_current_query(s)
            && !s.database_row_er_foreground()
            && s.query_ask_owner().as_ref() == Some(&self.owner)
            && s.tabs
                .selected()
                .is_some_and(|tab| tab.id == self.editor_tab)
    }

    fn owns(&self, s: &AppState) -> bool {
        self.same_focus_owner(s)
            && s.query_review_ready()
            && s.query_generation == self.generation
            && self.editor.matches(&s.sql)
    }
}

struct Pending {
    lease: EditorLease,
    sql: String,
    // The vetted statement is an exact prefix of the displayed SQL, which
    // may also include whitespace and its original trailing separator.
    policy_len: usize,
    display: ReviewDisplay,
    copied_until: Option<f64>,
}

/// An informational refusal never holds the statement or the backend error.
struct SafeNotice {
    lease: EditorLease,
    copied_until: Option<f64>,
    read_only: bool,
}

/// Only the existing scoped review flow may request this refusal notice.
pub(crate) enum ReadOnlyNoticeScope {
    Reviewed(Opener),
}

struct ReadOnlyFlight {
    notice: SafeNotice,
    delivered: bool,
}

impl From<Pending> for SafeNotice {
    fn from(p: Pending) -> Self {
        Self {
            lease: p.lease,
            copied_until: None,
            read_only: false,
        }
    }
}

impl SafeNotice {
    fn text_key(&self) -> &'static str {
        if self.read_only {
            READ_ONLY_NOTICE_TEXT
        } else {
            SAFE_NOTICE_TEXT
        }
    }
}

fn expire_copy(until: &mut Option<f64>, tx: &mut Tx) -> bool {
    let Some(deadline) = *until else {
        return false;
    };
    if tx.clock() >= deadline {
        *until = None;
        return true;
    }
    tx.wake_at(deadline);
    false
}

fn safe_notice_controls_focused(tx: &Tx) -> bool {
    matches!(
        tx.focused(),
        Some(SAFE_NOTICE_OK | SAFE_NOTICE_X | SAFE_NOTICE_COPY)
    )
}

// Pointer identity cannot alias an old button callback, even if a later
// review is of the same bytes. Consume before all confirmation checks.
#[derive(Default)]
pub(super) struct Review {
    pending: OneShot<Pending>,
    safe_notice: OneShot<SafeNotice>,
    read_only_flight: Option<ReadOnlyFlight>,
    focus: bool,
    epoch: u64,
}

impl Review {
    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.safe_notice.clear();
        self.read_only_flight = None;
        self.focus = false;
    }

    fn arm(&mut self, draft: Pending) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending.arm(draft);
        self.safe_notice.clear();
        self.focus = true;
    }

    fn arm_safe_notice(&mut self, draft: Pending) {
        self.epoch = self.epoch.wrapping_add(1);
        self.safe_notice.arm(draft.into());
        self.focus = true;
    }

    fn take_safe_notice(&mut self, token: &Rc<()>) -> Option<SafeNotice> {
        let notice = self.safe_notice.take(token)?;
        self.focus = false;
        Some(notice)
    }

    fn take(&mut self, token: &Rc<()>) -> Option<Pending> {
        let pending = self.pending.take(token)?;
        self.focus = false;
        Some(pending)
    }
}

impl AppState {
    pub(crate) fn query_review_owner(
        &self,
        ask: Option<&AskOwner>,
    ) -> Result<Option<ReviewOwner>, &'static str> {
        let attached = self.desktop.native_navigator_objects_attachment();
        let id = self.desktop_connection.as_deref();
        let engine = match attached.as_ref() {
            Some(live) if id == Some(live.connection.as_str()) => Some(live.engine.as_str()),
            // A saved profile can require review, but can never authorize a run.
            _ if self.desktop.supports_native_query_stop() => self
                .visible_profiles()
                .iter()
                .find(|p| Some(p.id.as_str()) == id && statement_review(&p.engine).is_some())
                .map(|p| p.engine.as_str()),
            _ => None,
        };
        let Some(policy) = engine.and_then(statement_review) else {
            return Ok(None);
        };
        let owner = self
            .query_ask_owner()
            .filter(|owner| {
                Some(owner.attachment.engine.as_str()) == engine
                    && ask.is_none_or(|expected| expected == owner)
                    && self.query_review_ready()
            })
            .ok_or(policy.owner_error)?;
        Ok(Some(ReviewOwner { owner, policy }))
    }

    fn query_review_ready(&self) -> bool {
        !self.query_database_switch.busy()
            && self.connect_loading.is_none()
            && self.query_loading.is_none()
            && self.native_query.is_none()
            && self.sql.composition().is_none()
            && !self.database_row_er_foreground()
    }

    pub(crate) fn query_review_pending(&self) -> bool {
        self.query_editor_tabs
            .execution_review
            .pending
            .current()
            .is_some()
            || self.native_query_transactions.blocks_execution(self)
    }

    pub(crate) fn query_safety_notice_active(&self) -> bool {
        self.query_editor_tabs
            .execution_review
            .safe_notice
            .current()
            .is_some_and(|(_, notice)| notice.lease.owns(self))
    }

    fn query_evaluation(&self, sql: &str) -> (Disposition, ReviewDisplay) {
        evaluate(
            sql,
            self.desktop.read_native_safe_mode().ok(),
            self.desktop.confirm_dangerous_execution(),
        )
    }

    fn review_execution_text(&self) -> Result<Option<String>, String> {
        self.sql.review_execution_text(|doc| {
            execution_ask::canonical_ranges(doc, self.desktop.editor_statement_ranges(doc))
        })
    }

    pub(crate) fn prepare_query_review(
        &mut self,
        editor_tab: u32,
        sql: String,
        ReviewOwner { owner, policy }: ReviewOwner,
        opener: Opener,
    ) {
        if self.query_safety_notice_active() {
            return;
        }
        let Some(lease) =
            EditorLease::capture(self, owner, editor_tab, self.query_generation, opener)
        else {
            return;
        };
        let mut p = Pending {
            lease,
            policy_len: sql.len(),
            sql,
            display: ReviewDisplay::default(),
            copied_until: None,
        };
        if !p.lease.owns(self) {
            return;
        }
        // The resolver also handles whole-document caret position. Reparse
        // the actual payload to rule out invalid/ambiguous statement ranges.
        let canonical =
            execution_ask::canonical_ranges(&p.sql, self.desktop.editor_statement_ranges(&p.sql));
        if !canonical.is_ok_and(|rs| matches!(rs.as_slice(), [r] if p.sql.get(r.clone()).map(str::trim) == Some(p.sql.as_str()))) {
            self.query_action_notice(policy.statement_error);
            return;
        }
        if (policy.is_transaction)(&p.sql) {
            if !self.desktop.supports_native_query_transactions() {
                self.query_action_notice(policy.transaction_error);
                return;
            }
            // These exact transaction-control bytes are scoped to the same
            // attached editor session and do not need the data-risk review
            // reserved for statements whose write effect is uncertain.
            self.issue_prepared_query(editor_tab, p.sql, Some(p.lease.owner), None);
            return;
        }
        let (decision, display) = self.query_evaluation(&p.sql);
        match decision {
            Disposition::Block if display.proven_safe_mode_block => {
                self.results.notice = None;
                self.query_editor_tabs.execution_review.arm_safe_notice(p);
            }
            Disposition::Block => self.query_action_notice(
                "Safe Mode blocked this statement or its execution risk could not be verified.",
            ),
            Disposition::Issue => self.issue_prepared_query(
                editor_tab,
                p.sql,
                Some(p.lease.owner),
                Some(ReadOnlyNoticeScope::Reviewed(p.lease.opener)),
            ),
            Disposition::Review => {
                // Preserve a proven outer separator only for this review.
                // The ordinary safe Issue path keeps its existing payload.
                let Some(review_sql) = self.review_execution_text().ok().flatten().filter(|text| {
                    text == &p.sql
                        || text.strip_suffix(';').map(str::trim_end) == Some(p.sql.as_str())
                }) else {
                    self.query_action_notice(policy.statement_error);
                    return;
                };
                p.sql = review_sql;
                p.display = display;
                self.query_editor_tabs.execution_review.arm(p);
            }
        }
    }

    // The receipt follows a single accepted owned Run, not the parked result
    // slot or the running query (which terminal delivery may already clear).
    pub(crate) fn arm_query_read_only_flight(
        &mut self,
        editor_tab: u32,
        generation: u32,
        owner: AskOwner,
        scope: ReadOnlyNoticeScope,
    ) {
        let ReadOnlyNoticeScope::Reviewed(opener) = scope;
        if !matches!(opener, Opener::Toolbar | Opener::Editor)
            || self.query_ask_owner().as_ref() != Some(&owner)
            || !self.tabs.selected().is_some_and(|tab| tab.id == editor_tab)
            || self.database_row_er_foreground()
            || self.sql.composition().is_some()
        {
            return;
        }
        let Some(lease) = EditorLease::capture(self, owner, editor_tab, generation, opener) else {
            return;
        };
        let notice = SafeNotice {
            lease,
            copied_until: None,
            read_only: true,
        };
        self.query_editor_tabs.execution_review.read_only_flight = Some(ReadOnlyFlight {
            notice,
            delivered: false,
        });
    }

    pub(crate) fn retire_query_read_only_flight(&mut self) {
        self.query_editor_tabs.execution_review.read_only_flight = None;
    }

    pub(crate) fn stage_query_read_only_receipt(
        &mut self,
        generation: u32,
        reason: Option<NativeQueryBlockReason>,
    ) {
        let Some(flight) = self
            .query_editor_tabs
            .execution_review
            .read_only_flight
            .as_mut()
            .filter(|flight| flight.notice.lease.generation == generation && !flight.delivered)
        else {
            return;
        };
        let accepted = matches!(reason, Some(NativeQueryBlockReason::ReadOnly { editor_tab, target, attachment })
            if editor_tab == flight.notice.lease.editor_tab
                && target == flight.notice.lease.owner.target
                && attachment == flight.notice.lease.owner.attachment);
        if accepted {
            flight.delivered = true;
        } else {
            self.retire_query_read_only_flight();
        }
    }

    pub(crate) fn settle_query_read_only_notice(&mut self, tx: &mut Tx) -> bool {
        let Some(flight) = self
            .query_editor_tabs
            .execution_review
            .read_only_flight
            .as_ref()
        else {
            return false;
        };
        let same_owner = flight.notice.lease.same_focus_owner(self)
            && self.query_generation == flight.notice.lease.generation
            && flight.notice.lease.editor.matches(&self.sql)
            && self.sql.composition().is_none();
        let is_delivered = flight.delivered;
        if !same_owner {
            self.retire_query_read_only_flight();
            return false;
        }
        if !is_delivered {
            return false;
        }
        let Some(flight) = self
            .query_editor_tabs
            .execution_review
            .read_only_flight
            .take()
        else {
            return false;
        };
        let expected_focus = match flight.notice.lease.opener {
            Opener::Toolbar => execution_ask::RUN_KEY,
            Opener::Editor => "sql-editor-scroll",
            Opener::Results(_) => return false,
        };
        if tx.focused() != Some(expected_focus)
            || !flight.notice.lease.owns(self)
            || crate::app::workspace_fallback_keys_blocked(self)
            || self.query_review_pending()
            || self.running_close_request.is_some()
            || self.connection_dialog_open
            || self.import_dialog_open
            || self.connection_rename.is_some()
            || self.toolbar_history_clear_dialog().is_some()
            || self.query_database_picker_tab.is_some()
            || self.results.export_dialog.is_some()
            || self.native_object_search_is_current()
            || self.navigator_value_search_is_current()
            || crate::views::native_table_import::active(self)
            || self.ai_write_proposal.current().is_some()
            || self.sql.has_completion()
        {
            return false;
        }
        let review = &mut self.query_editor_tabs.execution_review;
        review.epoch = review.epoch.wrapping_add(1);
        review.safe_notice.arm(flight.notice);
        tx.focus(SAFE_NOTICE_OK, false);
        true
    }

    pub(crate) fn focus_new_query_review(&mut self, tx: &mut Tx) {
        let review = &mut self.query_editor_tabs.execution_review;
        if std::mem::take(&mut review.focus) {
            tx.focus(
                if review.safe_notice.current().is_some() {
                    SAFE_NOTICE_OK
                } else {
                    CLOSE
                },
                false,
            );
        }
    }

    pub(crate) fn retire_stale_query_review(&mut self, tx: &mut Tx) -> bool {
        if let Some((token, notice)) = self
            .query_editor_tabs
            .execution_review
            .safe_notice
            .current()
        {
            if !notice.lease.owns(self) {
                let token = Rc::clone(token);
                self.dismiss_safe_notice(tx, &token);
                return true;
            }
        }
        let review = &mut self.query_editor_tabs.execution_review;
        if review
            .safe_notice
            .current_mut()
            .is_some_and(|n| expire_copy(&mut n.copied_until, tx))
            || review
                .pending
                .current_mut()
                .is_some_and(|p| expire_copy(&mut p.copied_until, tx))
        {
            return true;
        }
        let Some((_, old)) = self.query_editor_tabs.execution_review.pending.current() else {
            return false;
        };
        if old.lease.owns(self) {
            return false;
        }
        let restore = old.lease.same_focus_owner(self)
            && matches!(tx.focused(), Some(CLOSE | CANCEL | CONFIRM | COPY));
        let opener = old.lease.opener;
        self.query_editor_tabs.execution_review.clear();
        if restore {
            self.restore_ask_opener(tx, opener);
        }
        true
    }

    fn dismiss_safe_notice(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let Some(notice) = self
            .query_editor_tabs
            .execution_review
            .take_safe_notice(token)
        else {
            return;
        };
        if notice.lease.same_focus_owner(self) && safe_notice_controls_focused(tx) {
            self.restore_ask_opener(tx, notice.lease.opener);
        }
    }

    fn copy_safe_notice(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let review = &self.query_editor_tabs.execution_review;
        if !review
            .safe_notice
            .get(token)
            .is_some_and(|n| n.lease.owns(self))
        {
            return;
        }
        let review = &mut self.query_editor_tabs.execution_review;
        if let Some(notice) = review.safe_notice.current_mut() {
            tx.copy(t(notice.text_key()).to_owned());
            let until = tx.clock() + 1.5;
            notice.copied_until = Some(until);
            tx.wake_at(until);
        }
    }

    fn copy_query_review(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let review = &self.query_editor_tabs.execution_review;
        if !review
            .pending
            .get(token)
            .is_some_and(|p| p.lease.owns(self))
        {
            return;
        }
        let review = &mut self.query_editor_tabs.execution_review;
        if let Some(pending) = review.pending.current_mut() {
            let until = tx.clock() + 2.0;
            pending.copied_until = Some(until);
            tx.copy(pending.sql.clone());
            tx.wake_at(until);
        }
    }

    #[cfg(test)]
    fn with_query_review_sql(&self, token: &Rc<()>, copy: impl FnOnce(&str)) {
        let Some((current, pending)) = self.query_editor_tabs.execution_review.pending.current()
        else {
            return;
        };
        if Rc::ptr_eq(current, token) && pending.lease.owns(self) {
            copy(&pending.sql);
        }
    }

    fn finish_query_review(&mut self, tx: &mut Tx, token: &Rc<()>, approved: bool) {
        let Some(p) = self.query_editor_tabs.execution_review.take(token) else {
            return;
        };
        let owns = p.lease.owns(self);
        if p.lease.same_focus_owner(self) {
            self.restore_ask_opener(tx, p.lease.opener);
        }
        if !approved || !owns {
            return;
        }
        let current = self.review_execution_text();
        if current.ok().flatten().as_deref() != Some(p.sql.as_str()) {
            self.query_action_notice("The selected statement changed. Run again to review it.");
            return;
        }
        // A changed policy must not accidentally turn a once-reviewed draft
        // into exempt execution; use fresh Run to resolve policy changes.
        let Some(policy_sql) = p.sql.get(..p.policy_len) else {
            return;
        };
        if self.query_evaluation(policy_sql).0 != Disposition::Review {
            self.query_action_notice(
                "Query safety settings changed. Run again to review this statement.",
            );
            return;
        }
        self.issue_prepared_query(
            p.lease.editor_tab,
            p.sql,
            Some(p.lease.owner),
            Some(ReadOnlyNoticeScope::Reviewed(p.lease.opener)),
        );
    }
}

mod view;
pub(crate) use view::mount;

#[cfg(test)]
mod tests;
