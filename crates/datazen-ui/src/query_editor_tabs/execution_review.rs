//! Native SQLite Current/Selection preflight. The host remains authoritative
//! for read-only/Safe Mode and validates the same attachment at admission.
use std::rc::Rc;

use datazen_ui_api::{
    assess_classified_execution_risk, classify_risk, ExecutionRiskMode, HardBlockReason,
    NativeQueryBlockReason, SqlRiskClassification, SqlRiskFindingType,
};
use rune::Tx;

use super::{
    execution_ask::{self, AskOwner, Opener},
    QueryEditorViewport,
};
use crate::{
    i18n::t,
    sql_editor::Selection,
    ui::{
        confirm_dialog::{ConfirmDialog, ConfirmKind},
        dialog::Dialog,
        kit::kit,
    },
    AppState,
};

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

const SQLITE_TRANSACTION_NOTICE: &str = "Transaction-control SQL is unavailable in this SQLite editor because it cannot guarantee the same database session across runs.";

/// Only examine the first bare keyword of a canonical SQLite statement.
/// This is a refusal by command family, not a grammar validator or a
/// transaction-state probe. In particular, a trigger body's BEGIN/END or
/// a quoted savepoint name cannot change which command the user authored.
fn authored_sqlite_transaction_control(mut sql: &str) -> bool {
    loop {
        sql =
            sql.trim_start_matches(|ch: char| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}'));
        if let Some(rest) = sql.strip_prefix('\u{feff}') {
            sql = rest;
        } else if let Some(line) = sql.strip_prefix("--") {
            let Some((_, rest)) = line.split_once('\n') else {
                return false;
            };
            sql = rest;
        } else if let Some(comment) = sql.strip_prefix("/*") {
            let Some((_, rest)) = comment.split_once("*/") else {
                return false;
            };
            sql = rest;
        } else {
            break;
        }
    }
    // SQLite bare identifiers accept '$' in the tail and non-ASCII bytes.
    // Do not accept e.g. BEGIN_foo, BEGIN$foo or BEGINé as the keyword.
    let len = sql
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'$') || *b >= 0x80)
        .count();
    let head = &sql[..len];
    ["BEGIN", "COMMIT", "END", "ROLLBACK", "SAVEPOINT", "RELEASE"]
        .iter()
        .any(|keyword| head.eq_ignore_ascii_case(keyword))
}

pub(crate) enum Guard {
    OutsideScope,
    Blocked,
    Scoped(AskOwner),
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

struct Pending {
    viewport: QueryEditorViewport,
    owner: AskOwner,
    editor_tab: u32,
    generation: u32,
    editor_identity: Rc<()>,
    revision: u64,
    selection: Selection,
    sql: String,
    terminator_preserved: bool,
    opener: Opener,
    display: ReviewDisplay,
    copied_until: Option<f64>,
}

impl Pending {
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
            && Rc::ptr_eq(s.sql.query_document_stamp().0, &self.editor_identity)
            && s.sql.query_document_stamp().1 == self.revision
            && s.sql.selection() == &self.selection
    }
}

/// A refusal is informational only. Keep the exact draft lease, never its
/// statement, backend error text, or an execution/approval capability.
struct SafeNotice {
    viewport: QueryEditorViewport,
    owner: AskOwner,
    editor_tab: u32,
    generation: u32,
    editor_identity: Rc<()>,
    revision: u64,
    selection: Selection,
    opener: Opener,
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
            viewport: p.viewport,
            owner: p.owner,
            editor_tab: p.editor_tab,
            generation: p.generation,
            editor_identity: p.editor_identity,
            revision: p.revision,
            selection: p.selection,
            opener: p.opener,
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

    fn document_matches(&self, s: &AppState) -> bool {
        Rc::ptr_eq(s.sql.query_document_stamp().0, &self.editor_identity)
            && s.sql.query_document_stamp().1 == self.revision
            && s.sql.selection() == &self.selection
            && s.sql.composition().is_none()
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
            && Rc::ptr_eq(s.sql.query_document_stamp().0, &self.editor_identity)
            && s.sql.query_document_stamp().1 == self.revision
            && s.sql.selection() == &self.selection
    }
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
    pending: Option<(Rc<()>, Pending)>,
    safe_notice: Option<(Rc<()>, SafeNotice)>,
    read_only_flight: Option<ReadOnlyFlight>,
    focus: bool,
    epoch: u64,
}

impl Review {
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.safe_notice = None;
        self.read_only_flight = None;
        self.focus = false;
    }

    fn arm(&mut self, draft: Pending) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending = Some((Rc::new(()), draft));
        self.safe_notice = None;
        self.focus = true;
    }

    fn arm_safe_notice(&mut self, draft: Pending) {
        self.epoch = self.epoch.wrapping_add(1);
        self.safe_notice = Some((Rc::new(()), SafeNotice::from(draft)));
        self.focus = true;
    }

    fn take_safe_notice(&mut self, token: &Rc<()>) -> Option<SafeNotice> {
        if !self
            .safe_notice
            .as_ref()
            .is_some_and(|(current, _)| Rc::ptr_eq(current, token))
        {
            return None;
        }
        self.focus = false;
        self.safe_notice.take().map(|(_, notice)| notice)
    }

    fn take(&mut self, token: &Rc<()>) -> Option<Pending> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|(current, _)| Rc::ptr_eq(current, token))
        {
            return None;
        }
        self.focus = false;
        self.pending.take().map(|(_, p)| p)
    }
}

impl AppState {
    pub(crate) fn sqlite_query_review_guard(&self, ask: Option<&AskOwner>) -> Guard {
        let attached = self.desktop.native_navigator_objects_attachment();
        let known_sqlite = match attached.as_ref() {
            Some(owner)
                if self.desktop_connection.as_deref() == Some(owner.connection.as_str()) =>
            {
                owner.engine == "sqlite"
            }
            // A saved SQLite profile identifies a potentially affected route,
            // not permission to dispatch. Require the live owner below.
            _ => {
                self.desktop.supports_native_query_stop()
                    && self.desktop_connection.as_ref().is_some_and(|id| {
                        self.visible_connections()
                            .iter()
                            .any(|p| &p.id == id && p.engine == "sqlite")
                    })
            }
        };
        if !known_sqlite {
            return Guard::OutsideScope;
        }
        match self.query_ask_owner() {
            Some(owner)
                if owner.attachment.engine == "sqlite"
                    && ask.is_none_or(|expected| expected == &owner)
                    && self.query_review_ready() =>
            {
                Guard::Scoped(owner)
            }
            _ => Guard::Blocked,
        }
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
        self.query_editor_tabs.execution_review.pending.is_some()
            || self.native_query_transactions.blocks_execution(self)
    }

    pub(crate) fn query_safety_notice_active(&self) -> bool {
        self.query_editor_tabs
            .execution_review
            .safe_notice
            .as_ref()
            .is_some_and(|(_, notice)| notice.owns(self))
    }

    fn sqlite_query_evaluation(&self, sql: &str) -> (Disposition, ReviewDisplay) {
        evaluate(
            sql,
            self.desktop.read_native_safe_mode().ok(),
            self.desktop.confirm_dangerous_execution(),
        )
    }

    fn sqlite_review_execution_text(&self) -> Result<Option<String>, String> {
        self.sql.sqlite_review_execution_text(|doc| {
            execution_ask::canonical_ranges(doc, self.desktop.editor_statement_ranges(doc))
        })
    }

    pub(crate) fn prepare_sqlite_query_review(
        &mut self,
        editor_tab: u32,
        sql: String,
        owner: AskOwner,
        opener: Opener,
    ) {
        if self.query_safety_notice_active() {
            return;
        }
        let Some(viewport) = self.query_editor_viewport() else {
            return;
        };
        let (identity, revision) = self.sql.query_document_stamp();
        let mut p = Pending {
            viewport,
            owner,
            editor_tab,
            generation: self.query_generation,
            editor_identity: Rc::clone(identity),
            revision,
            selection: self.sql.selection().clone(),
            sql,
            terminator_preserved: false,
            opener,
            display: ReviewDisplay::default(),
            copied_until: None,
        };
        if !p.owns(self) {
            return;
        }
        // The resolver also handles whole-document caret position. Reparse
        // the actual payload to rule out invalid/ambiguous statement ranges.
        let canonical =
            execution_ask::canonical_ranges(&p.sql, self.desktop.editor_statement_ranges(&p.sql));
        if !canonical.is_ok_and(|rs| matches!(rs.as_slice(), [r] if p.sql.get(r.clone()).map(str::trim) == Some(p.sql.as_str()))) {
            self.query_action_notice("Could not verify the selected SQLite statement.");
            return;
        }
        if authored_sqlite_transaction_control(&p.sql)
            && !self.desktop.supports_native_query_transactions()
        {
            self.query_action_notice(SQLITE_TRANSACTION_NOTICE);
            return;
        }
        if authored_sqlite_transaction_control(&p.sql) {
            // These exact transaction-control bytes are scoped to the same
            // attached editor session and do not need the data-risk review
            // reserved for statements whose write effect is uncertain.
            self.issue_prepared_query(editor_tab, p.sql, Some(p.owner), None);
            return;
        }
        let (decision, display) = self.sqlite_query_evaluation(&p.sql);
        match decision {
            Disposition::Block if display.proven_safe_mode_block => {
                self.query_notice = None;
                self.query_editor_tabs.execution_review.arm_safe_notice(p);
            }
            Disposition::Block => self.query_action_notice(
                "Safe Mode blocked this statement or its execution risk could not be verified.",
            ),
            Disposition::Issue => self.issue_prepared_query(
                editor_tab,
                p.sql,
                Some(p.owner),
                Some(ReadOnlyNoticeScope::Reviewed(p.opener)),
            ),
            Disposition::Review => {
                // Preserve a proven outer separator only for this review.
                // The ordinary safe Issue path keeps its existing payload.
                let Ok(Some(review_sql)) = self.sqlite_review_execution_text() else {
                    self.query_action_notice("Could not verify the selected SQLite statement.");
                    return;
                };
                if review_sql != p.sql
                    && review_sql.strip_suffix(';').map(str::trim_end) != Some(p.sql.as_str())
                {
                    self.query_action_notice("Could not verify the selected SQLite statement.");
                    return;
                }
                p.terminator_preserved = p.sql != review_sql;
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
        let Some(viewport) = self.query_editor_viewport() else {
            return;
        };
        let (identity, revision) = self.sql.query_document_stamp();
        let notice = SafeNotice {
            viewport,
            owner,
            editor_tab,
            generation,
            editor_identity: Rc::clone(identity),
            revision,
            selection: self.sql.selection().clone(),
            opener,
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
            .filter(|flight| flight.notice.generation == generation && !flight.delivered)
        else {
            return;
        };
        let accepted = matches!(reason, Some(NativeQueryBlockReason::ReadOnly { editor_tab, target, attachment })
            if editor_tab == flight.notice.editor_tab
                && target == flight.notice.owner.target
                && attachment == flight.notice.owner.attachment);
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
        let same_owner = flight.notice.same_focus_owner(self)
            && self.query_generation == flight.notice.generation
            && flight.notice.document_matches(self);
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
        let expected_focus = match flight.notice.opener {
            Opener::Toolbar => execution_ask::RUN_KEY,
            Opener::Editor => "sql-editor-scroll",
            Opener::Results(_) => return false,
        };
        if tx.focused() != Some(expected_focus)
            || !flight.notice.owns(self)
            || crate::app::workspace_fallback_keys_blocked(self)
            || self.query_review_pending()
            || self.running_close_request.is_some()
            || self.connection_dialog_open
            || self.import_dialog_open
            || self.connection_rename.is_some()
            || self.toolbar_history_clear_dialog().is_some()
            || self.query_database_picker_tab.is_some()
            || self.query_export_dialog.is_some()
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
        review.safe_notice = Some((Rc::new(()), flight.notice));
        tx.focus(SAFE_NOTICE_OK, false);
        true
    }

    pub(crate) fn focus_new_query_review(&mut self, tx: &mut Tx) {
        let review = &mut self.query_editor_tabs.execution_review;
        if std::mem::take(&mut review.focus) {
            tx.focus(
                if review.safe_notice.is_some() {
                    SAFE_NOTICE_OK
                } else {
                    CLOSE
                },
                false,
            );
        }
    }

    pub(crate) fn retire_stale_query_review(&mut self, tx: &mut Tx) -> bool {
        if let Some((token, notice)) = self.query_editor_tabs.execution_review.safe_notice.as_ref()
        {
            if !notice.owns(self) {
                let token = Rc::clone(token);
                self.dismiss_safe_notice(tx, &token);
                return true;
            }
            if let Some(until) = notice.copied_until {
                if tx.clock() >= until {
                    let (_, notice) = self
                        .query_editor_tabs
                        .execution_review
                        .safe_notice
                        .as_mut()
                        .unwrap();
                    notice.copied_until = None;
                    return true;
                }
                tx.wake_at(until);
            }
        }
        if let Some((_, pending)) = self.query_editor_tabs.execution_review.pending.as_mut() {
            if let Some(until) = pending.copied_until {
                if tx.clock() >= until {
                    pending.copied_until = None;
                    return true;
                }
                tx.wake_at(until);
            }
        }
        let Some((_, old)) = self.query_editor_tabs.execution_review.pending.as_ref() else {
            return false;
        };
        if old.owns(self) {
            return false;
        }
        let restore = old.same_focus_owner(self)
            && matches!(tx.focused(), Some(CLOSE | CANCEL | CONFIRM | COPY));
        let opener = old.opener;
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
        if notice.same_focus_owner(self) && safe_notice_controls_focused(tx) {
            self.restore_ask_opener(tx, notice.opener);
        }
    }

    fn copy_safe_notice(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let Some((current, notice)) = self.query_editor_tabs.execution_review.safe_notice.as_ref()
        else {
            return;
        };
        if !Rc::ptr_eq(current, token) || !notice.owns(self) {
            return;
        }
        tx.copy(t(notice.text_key()).to_owned());
        let until = tx.clock() + 1.5;
        let (_, notice) = self
            .query_editor_tabs
            .execution_review
            .safe_notice
            .as_mut()
            .unwrap();
        notice.copied_until = Some(until);
        tx.wake_at(until);
    }

    fn copy_query_review(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let Some((current, pending)) = self.query_editor_tabs.execution_review.pending.as_ref()
        else {
            return;
        };
        if !Rc::ptr_eq(current, token) || !pending.owns(self) {
            return;
        }
        let sql = pending.sql.clone();
        let until = tx.clock() + 2.0;
        if let Some((current, pending)) = self.query_editor_tabs.execution_review.pending.as_mut() {
            if Rc::ptr_eq(current, token) {
                pending.copied_until = Some(until);
            }
        }
        tx.copy(sql);
        tx.wake_at(until);
    }

    #[cfg(test)]
    fn with_query_review_sql(&self, token: &Rc<()>, copy: impl FnOnce(&str)) {
        let Some((current, pending)) = self.query_editor_tabs.execution_review.pending.as_ref()
        else {
            return;
        };
        if Rc::ptr_eq(current, token) && pending.owns(self) {
            copy(&pending.sql);
        }
    }

    fn finish_query_review(&mut self, tx: &mut Tx, token: &Rc<()>, approved: bool) {
        let Some(p) = self.query_editor_tabs.execution_review.take(token) else {
            return;
        };
        let owns = p.owns(self);
        if p.same_focus_owner(self) {
            self.restore_ask_opener(tx, p.opener);
        }
        if !approved || !owns {
            return;
        }
        let current = self.sqlite_review_execution_text();
        if current.ok().flatten().as_deref() != Some(p.sql.as_str()) {
            self.query_action_notice("The selected statement changed. Run again to review it.");
            return;
        }
        // A changed policy must not accidentally turn a once-reviewed draft
        // into exempt execution; use fresh Run to resolve policy changes.
        let policy_sql = if p.terminator_preserved {
            let Some(sql) = p.sql.strip_suffix(';') else {
                return;
            };
            sql.trim_end()
        } else {
            p.sql.as_str()
        };
        if self.sqlite_query_evaluation(policy_sql).0 != Disposition::Review {
            self.query_action_notice(
                "Query safety settings changed. Run again to review this statement.",
            );
            return;
        }
        self.issue_prepared_query(
            p.editor_tab,
            p.sql,
            Some(p.owner),
            Some(ReadOnlyNoticeScope::Reviewed(p.opener)),
        );
    }
}

mod view;
pub(crate) use view::mount;

#[cfg(test)]
mod largest_review_witness;

#[cfg(test)]
mod tests;
