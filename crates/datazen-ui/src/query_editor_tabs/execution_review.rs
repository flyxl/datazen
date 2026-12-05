//! Native SQLite Current/Selection preflight. The host remains authoritative
//! for read-only/Safe Mode and validates the same attachment at admission.
use std::rc::Rc;

use datazen_ui_api::{assess_classified_execution_risk, classify_risk, ExecutionRiskMode, HardBlockReason, NativeQueryBlockReason, SqlRiskClassification, SqlRiskFindingType};
use rune::{col, icon, row, text, El, Tx};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, ControlSize};

use super::{execution_ask::{self, AskOwner, Opener}, QueryEditorViewport};
use crate::{i18n::t, sql_editor::Selection, ui::{dialog::Dialog, kit::kit}, AppState};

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

const SQLITE_TRANSACTION_NOTICE: &str =
    "Transaction-control SQL is unavailable in this SQLite editor because it cannot guarantee the same database session across runs.";

/// Only examine the first bare keyword of a canonical SQLite statement.
/// This is a refusal by command family, not a grammar validator or a
/// transaction-state probe. In particular, a trigger body's BEGIN/END or
/// a quoted savepoint name cannot change which command the user authored.
fn authored_sqlite_transaction_control(mut sql: &str) -> bool {
    loop {
        sql = sql.trim_start_matches(|ch: char| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}'));
        if let Some(rest) = sql.strip_prefix('\u{feff}') {
            sql = rest;
        } else if let Some(line) = sql.strip_prefix("--") {
            let Some((_, rest)) = line.split_once('\n') else { return false; };
            sql = rest;
        } else if let Some(comment) = sql.strip_prefix("/*") {
            let Some((_, rest)) = comment.split_once("*/") else { return false; };
            sql = rest;
        } else {
            break;
        }
    }
    // SQLite bare identifiers accept '$' in the tail and non-ASCII bytes.
    // Do not accept e.g. BEGIN_foo, BEGIN$foo or BEGINé as the keyword.
    let len = sql.bytes().take_while(|b| {
        b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'$') || *b >= 0x80
    }).count();
    let head = &sql[..len];
    ["BEGIN", "COMMIT", "END", "ROLLBACK", "SAVEPOINT", "RELEASE"]
        .iter().any(|keyword| head.eq_ignore_ascii_case(keyword))
}

pub(crate) enum Guard {
    OutsideScope,
    Blocked,
    Scoped(AskOwner),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition { Block, Issue, Review }

#[derive(Default)]
struct ReviewDisplay {
    high_risk: bool,
    proven_safe_mode_block: bool,
    findings: Vec<&'static str>,
}

fn evaluate(sql: &str, safe_mode: Option<bool>, confirm: Option<bool>) -> (Disposition, ReviewDisplay) {
    let assessment = classify_risk(sql);
    if assessment.statements.len() != 1 || assessment.classification == SqlRiskClassification::Unknown {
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
        findings: assessment.findings.iter().filter_map(|finding| {
            Some(match (finding.kind, finding.verb.as_str()) {
                (SqlRiskFindingType::Drop, _) => "query.editor.executionConfirm.findingDrop",
                (SqlRiskFindingType::Truncate, _) => "query.editor.executionConfirm.findingTruncate",
                (SqlRiskFindingType::NoWhere, "UPDATE") => "query.editor.executionConfirm.findingUpdateNoWhere",
                (SqlRiskFindingType::NoWhere, "DELETE") => "query.editor.executionConfirm.findingDeleteNoWhere",
                _ => return None,
            })
        }).collect(),
    };
    let risk = assess_classified_execution_risk(assessment, mode);
    if risk.hard_blocked {
        (Disposition::Block, ReviewDisplay {
            // Unknown classification returned above. A fail-closed policy
            // fallback is not proof that the user enabled Safe Mode.
            proven_safe_mode_block: safe_mode == Some(true)
                && risk.hard_block_reason == Some(HardBlockReason::SafeMode),
            ..ReviewDisplay::default()
        })
    }
    else if risk.needs_confirm { (Disposition::Review, display) }
    else { (Disposition::Issue, ReviewDisplay::default()) }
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
}

impl Pending {
    fn same_focus_owner(&self, s: &AppState) -> bool {
        self.viewport.owns_current_query(s)
            && !s.database_row_er_foreground()
            && s.query_ask_owner().as_ref() == Some(&self.owner)
            && s.tabs.selected().is_some_and(|tab| tab.id == self.editor_tab)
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
            viewport: p.viewport, owner: p.owner, editor_tab: p.editor_tab,
            generation: p.generation, editor_identity: p.editor_identity,
            revision: p.revision, selection: p.selection, opener: p.opener,
            copied_until: None, read_only: false,
        }
    }
}

impl SafeNotice {
    fn text_key(&self) -> &'static str {
        if self.read_only { READ_ONLY_NOTICE_TEXT } else { SAFE_NOTICE_TEXT }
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
            && s.tabs.selected().is_some_and(|tab| tab.id == self.editor_tab)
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
    matches!(tx.focused(), Some(SAFE_NOTICE_OK | SAFE_NOTICE_X | SAFE_NOTICE_COPY))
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
        if !self.safe_notice.as_ref().is_some_and(|(current, _)| Rc::ptr_eq(current, token)) {
            return None;
        }
        self.focus = false;
        self.safe_notice.take().map(|(_, notice)| notice)
    }

    fn take(&mut self, token: &Rc<()>) -> Option<Pending> {
        if !self.pending.as_ref().is_some_and(|(current, _)| Rc::ptr_eq(current, token)) {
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
            Some(owner) if self.desktop_connection.as_deref() == Some(owner.connection.as_str()) => {
                owner.engine == "sqlite"
            }
            // A saved SQLite profile identifies a potentially affected route,
            // not permission to dispatch. Require the live owner below.
            _ => self.desktop.supports_native_query_stop()
                && self.desktop_connection.as_ref().is_some_and(|id| {
                    self.visible_connections().iter().any(|p| &p.id == id && p.engine == "sqlite")
                }),
        };
        if !known_sqlite { return Guard::OutsideScope; }
        match self.query_ask_owner() {
            Some(owner) if owner.attachment.engine == "sqlite"
                && ask.is_none_or(|expected| expected == &owner)
                && self.query_review_ready() => Guard::Scoped(owner),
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
    }

    pub(crate) fn query_safety_notice_active(&self) -> bool {
        self.query_editor_tabs.execution_review.safe_notice.as_ref()
            .is_some_and(|(_, notice)| notice.owns(self))
    }

    fn sqlite_query_evaluation(&self, sql: &str) -> (Disposition, ReviewDisplay) {
        evaluate(sql, self.desktop.read_native_safe_mode().ok(), self.desktop.confirm_dangerous_execution())
    }

    fn sqlite_review_execution_text(&self) -> Result<Option<String>, String> {
        self.sql.sqlite_review_execution_text(|doc| execution_ask::canonical_ranges(
            doc, self.desktop.editor_statement_ranges(doc)))
    }

    pub(crate) fn prepare_sqlite_query_review(
        &mut self, editor_tab: u32, sql: String, owner: AskOwner, opener: Opener,
    ) {
        if self.query_safety_notice_active() { return; }
        let Some(viewport) = self.query_editor_viewport() else { return; };
        let (identity, revision) = self.sql.query_document_stamp();
        let mut p = Pending { viewport, owner, editor_tab, generation: self.query_generation,
            editor_identity: Rc::clone(identity), revision, selection: self.sql.selection().clone(), sql,
            terminator_preserved: false, opener, display: ReviewDisplay::default() };
        if !p.owns(self) { return; }
        // The resolver also handles whole-document caret position. Reparse
        // the actual payload to rule out invalid/ambiguous statement ranges.
        let canonical = execution_ask::canonical_ranges(&p.sql, self.desktop.editor_statement_ranges(&p.sql));
        if !canonical.is_ok_and(|rs| matches!(rs.as_slice(), [r] if p.sql.get(r.clone()).map(str::trim) == Some(p.sql.as_str()))) {
            self.query_action_notice("Could not verify the selected SQLite statement.");
            return;
        }
        if authored_sqlite_transaction_control(&p.sql) {
            self.query_action_notice(SQLITE_TRANSACTION_NOTICE);
            return;
        }
        let (decision, display) = self.sqlite_query_evaluation(&p.sql);
        match decision {
            Disposition::Block if display.proven_safe_mode_block => {
                self.query_notice = None;
                self.query_editor_tabs.execution_review.arm_safe_notice(p);
            }
            Disposition::Block => self.query_action_notice("Safe Mode blocked this statement or its execution risk could not be verified."),
            Disposition::Issue => self.issue_prepared_query(
                editor_tab, p.sql, Some(p.owner), Some(ReadOnlyNoticeScope::Reviewed(p.opener)),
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
        &mut self, editor_tab: u32, generation: u32, owner: AskOwner, scope: ReadOnlyNoticeScope,
    ) {
        let ReadOnlyNoticeScope::Reviewed(opener) = scope;
        if !matches!(opener, Opener::Toolbar | Opener::Editor)
            || self.query_ask_owner().as_ref() != Some(&owner)
            || !self.tabs.selected().is_some_and(|tab| tab.id == editor_tab)
            || self.database_row_er_foreground() || self.sql.composition().is_some()
        {
            return;
        }
        let Some(viewport) = self.query_editor_viewport() else { return; };
        let (identity, revision) = self.sql.query_document_stamp();
        let notice = SafeNotice {
            viewport, owner, editor_tab, generation, editor_identity: Rc::clone(identity),
            revision, selection: self.sql.selection().clone(), opener, copied_until: None,
            read_only: true,
        };
        self.query_editor_tabs.execution_review.read_only_flight =
            Some(ReadOnlyFlight { notice, delivered: false });
    }

    pub(crate) fn retire_query_read_only_flight(&mut self) {
        self.query_editor_tabs.execution_review.read_only_flight = None;
    }

    pub(crate) fn stage_query_read_only_receipt(
        &mut self, generation: u32, reason: Option<NativeQueryBlockReason>,
    ) {
        let Some(flight) = self.query_editor_tabs.execution_review.read_only_flight.as_mut()
            .filter(|flight| flight.notice.generation == generation && !flight.delivered)
        else { return; };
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
        let Some(flight) = self.query_editor_tabs.execution_review.read_only_flight.as_ref() else {
            return false;
        };
        let same_owner = flight.notice.same_focus_owner(self)
            && self.query_generation == flight.notice.generation && flight.notice.document_matches(self);
        let is_delivered = flight.delivered;
        if !same_owner {
            self.retire_query_read_only_flight();
            return false;
        }
        if !is_delivered { return false; }
        let Some(flight) = self.query_editor_tabs.execution_review.read_only_flight.take() else {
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
            || self.connection_dialog_open || self.import_dialog_open || self.connection_rename.is_some()
            || self.toolbar_history_clear_dialog().is_some()
            || self.query_database_picker_tab.is_some() || self.query_export_dialog.is_some()
            || self.native_object_search_is_current() || self.navigator_value_search_is_current()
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
            tx.focus(if review.safe_notice.is_some() { SAFE_NOTICE_OK } else { CLOSE }, false);
        }
    }

    pub(crate) fn retire_stale_query_review(&mut self, tx: &mut Tx) -> bool {
        if let Some((token, notice)) = self.query_editor_tabs.execution_review.safe_notice.as_ref() {
            if !notice.owns(self) {
                let token = Rc::clone(token);
                self.dismiss_safe_notice(tx, &token);
                return true;
            }
            if let Some(until) = notice.copied_until {
                if tx.clock() >= until {
                    let (_, notice) = self.query_editor_tabs.execution_review.safe_notice.as_mut().unwrap();
                    notice.copied_until = None;
                    return true;
                }
                tx.wake_at(until);
            }
        }
        let Some((_, old)) = self.query_editor_tabs.execution_review.pending.as_ref() else { return false; };
        if old.owns(self) { return false; }
        let restore = old.same_focus_owner(self)
            && matches!(tx.focused(), Some(CLOSE | CANCEL | CONFIRM | COPY));
        let opener = old.opener;
        self.query_editor_tabs.execution_review.clear();
        if restore { self.restore_ask_opener(tx, opener); }
        true
    }

    fn dismiss_safe_notice(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let Some(notice) = self.query_editor_tabs.execution_review.take_safe_notice(token) else { return; };
        if notice.same_focus_owner(self) && safe_notice_controls_focused(tx) {
            self.restore_ask_opener(tx, notice.opener);
        }
    }

    fn copy_safe_notice(&mut self, tx: &mut Tx, token: &Rc<()>) {
        let Some((current, notice)) = self.query_editor_tabs.execution_review.safe_notice.as_ref() else { return; };
        if !Rc::ptr_eq(current, token) || !notice.owns(self) { return; }
        tx.copy(t(notice.text_key()).to_owned());
        let until = tx.clock() + 1.5;
        let (_, notice) = self.query_editor_tabs.execution_review.safe_notice.as_mut().unwrap();
        notice.copied_until = Some(until);
        tx.wake_at(until);
    }

    fn copy_query_review(&self, tx: &mut Tx, token: &Rc<()>) {
        self.with_query_review_sql(token, |sql| tx.copy(sql.to_owned()));
    }

    fn with_query_review_sql(&self, token: &Rc<()>, copy: impl FnOnce(&str)) {
        let Some((current, p)) = self.query_editor_tabs.execution_review.pending.as_ref() else { return; };
        if Rc::ptr_eq(current, token) && p.owns(self) {
            copy(&p.sql);
        }
    }

    fn finish_query_review(&mut self, tx: &mut Tx, token: &Rc<()>, approved: bool) {
        let Some(p) = self.query_editor_tabs.execution_review.take(token) else { return; };
        let owns = p.owns(self);
        if p.same_focus_owner(self) {
            self.restore_ask_opener(tx, p.opener);
        }
        if !approved || !owns { return; }
        let current = self.sqlite_review_execution_text();
        if current.ok().flatten().as_deref() != Some(p.sql.as_str()) {
            self.query_action_notice("The selected statement changed. Run again to review it.");
            return;
        }
        // A changed policy must not accidentally turn a once-reviewed draft
        // into exempt execution; use fresh Run to resolve policy changes.
        let policy_sql = if p.terminator_preserved {
            let Some(sql) = p.sql.strip_suffix(';') else { return; };
            sql.trim_end()
        } else {
            p.sql.as_str()
        };
        if self.sqlite_query_evaluation(policy_sql).0 != Disposition::Review {
            self.query_action_notice("Query safety settings changed. Run again to review this statement.");
            return;
        }
        self.issue_prepared_query(
            p.editor_tab, p.sql, Some(p.owner), Some(ReadOnlyNoticeScope::Reviewed(p.opener)),
        );
    }
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    let r = &s.query_editor_tabs.execution_review;
    if let Some((token, notice)) = r.safe_notice.as_ref().filter(|(_, notice)| notice.owns(s)) {
        mount_safe_notice(token, notice, r.epoch, dark, layer);
        return;
    }
    let Some((token, p)) = r.pending.as_ref() else { return; };
    if !p.owns(s) { return; }
    let k = kit(dark);
    let action = |approved| {
        let token = Rc::clone(token);
        move |s: &mut AppState, tx: &mut Tx| s.finish_query_review(tx, &token, approved)
    };
    let button = |label, id: &'static str, variant, approved| {
        let invoke = action(approved);
        let button = Button::new(label).variant(variant).control_size(ControlSize::Regular)
            .build(k).h(32.0).key(id).on_press_tx(invoke.clone());
        crate::ui::dialog::focused_enter(button, id.to_owned(), invoke)
    };
    let copy_token = Rc::clone(token);
    let copy = move |s: &mut AppState, tx: &mut Tx| s.copy_query_review(tx, &copy_token);
    let copy_button = Button::new(t("query.editor.executionConfirm.copySql"))
        .variant(ButtonVariant::Ghost).control_size(ControlSize::Small)
        .build(k).key(COPY).on_press_tx(copy.clone());
    let copy_button = crate::ui::dialog::focused_enter(copy_button, COPY.to_owned(), copy);
    let findings = col().gap(4.0).w_full().min_w(0.0)
        .children(p.display.findings.iter().enumerate().map(|(idx, key)| {
            text(t(key)).key(format!("{DIALOG}-finding-{idx}"))
                .font(k.ty.text_small).color(k.c.text_base).wrap_anywhere()
        }));
    Dialog::new(DIALOG, t("query.editor.executionConfirm.highRiskTitle"))
        .open(true)
        .open_epoch(r.epoch)
        .width(512.0)
        .fit()
        .body_max_height(264.0)
        .child(row().w_full().children(p.display.high_risk.then(|| {
            Badge::new(t("query.editor.executionConfirm.badgeHighRisk"))
                .variant(BadgeVariant::Accent).build(k).key("query-dangerous-review-risk-badge")
        })))
        .child(text(t("query.editor.executionConfirm.highRiskMessage"))
            .key("query-dangerous-review-description").font(k.ty.text_small).color(k.c.text_base).wrap_anywhere())
        .child(findings)
        .child(row().w_full().justify_end().child(copy_button))
        .child(text(p.sql.clone()).key("query-dangerous-review-sql").font(k.ty.mono)
            .color(k.c.text_base).w_full().min_w(0.0).wrap_anywhere())
        .footer(row().w_full().justify_end().gap(8.0)
            .child(button(t("common.cancel"), CANCEL, ButtonVariant::Ghost, false))
            .child(button(t("query.editor.executionConfirm.confirmExecute"), CONFIRM, ButtonVariant::Danger, true)))
        .on_close_tx_with_focused_enter(action(false))
        .build(k, layer);
}

fn mount_safe_notice(token: &Rc<()>, notice: &SafeNotice, epoch: u64, dark: bool, layer: &mut Vec<El>) {
    let k = kit(dark);
    let close_token = Rc::clone(token);
    let close = move |s: &mut AppState, tx: &mut Tx| s.dismiss_safe_notice(tx, &close_token);
    let copy_token = Rc::clone(token);
    let copy = move |s: &mut AppState, tx: &mut Tx| s.copy_safe_notice(tx, &copy_token);
    let copy_button = Button::new(t(if notice.copied_until.is_some() { "common.copied" } else { "common.copy" }))
        .variant(ButtonVariant::Ghost).control_size(ControlSize::Regular).build(k)
        .key(SAFE_NOTICE_COPY).on_press_tx(copy.clone());
    let ok = Button::new(t("common.ok")).variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Regular).build(k).key(SAFE_NOTICE_OK).on_press_tx(close.clone());
    Dialog::new(SAFE_NOTICE, t("common.error"))
        .open(true).open_epoch(epoch).width(384.0).fit().body_max_height(240.0)
        .child(row().w_full().min_w(0.0).gap(12.0)
            .child(icon(&crate::icons::ICON_CIRCLE_ALERT, 20.0).color(k.c.danger.fg).a11y_hidden())
            .child(text(t(notice.text_key())).key("query-safe-mode-result-message-text")
                .font(k.ty.text_small).color(k.c.text_base).min_w(0.0).grow(1.0).wrap_anywhere()))
        .footer(row().w_full().justify_between().gap(8.0)
            .child(crate::ui::dialog::focused_enter(copy_button, SAFE_NOTICE_COPY.to_owned(), copy))
            .child(crate::ui::dialog::focused_enter(ok, SAFE_NOTICE_OK.to_owned(), close.clone())))
        .on_close_tx_with_focused_enter(close)
        .build(k, layer);
}

#[cfg(test)]
mod largest_review_witness {
    use super::*;
    use super::super::largest_target::{self, ModelTarget, PlanRefusal};

    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum Refused { Owner, Draft, Selection, Policy, Target, Plan(PlanRefusal), Consumed }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Policy { safe: bool, confirm: bool }

    impl Policy {
        fn read(s: &AppState) -> Result<Self, Refused> {
            Ok(Self {
                safe: s.desktop.read_native_safe_mode().map_err(|_| Refused::Policy)?,
                confirm: s.desktop.confirm_dangerous_execution().ok_or(Refused::Policy)?,
            })
        }
        fn classify(self, sql: &str) -> (Disposition, ReviewDisplay) {
            evaluate(sql, Some(self.safe), Some(self.confirm))
        }
    }

    fn plan(s: &AppState, owner: &AskOwner) -> Result<ModelTarget, Refused> {
        if !matches!(s.sqlite_query_review_guard(Some(owner)), Guard::Scoped(_)) {
            return Err(Refused::Owner);
        }
        if s.sql.has_query_execution_selection() { return Err(Refused::Selection); }
        let result = largest_target::plan_for_review_model(s.sql.doc(), s.sql.selection().main().head,
            |doc| execution_ask::canonical_ranges(doc, s.desktop.editor_statement_ranges(doc)).map_err(|_| ()));
        if !matches!(s.sqlite_query_review_guard(Some(owner)), Guard::Scoped(_)) {
            return Err(Refused::Owner);
        }
        result.map_err(Refused::Plan)
    }

    // Intentionally has no issue/submit call or mutation to the real review queue.
    pub(super) struct Witness(Option<(Pending, ModelTarget, Policy)>);
    impl Witness {
        pub(super) fn freeze(s: &AppState) -> Result<Self, Refused> {
            if s.query_review_pending() { return Err(Refused::Owner); }
            let Some(owner) = s.query_ask_owner() else { return Err(Refused::Owner); };
            let proof = plan(s, &owner)?;
            let sql = proof.bytes(s.sql.doc()).ok_or(Refused::Target)?.to_owned();
            if authored_sqlite_transaction_control(&sql) { return Err(Refused::Target); }
            let policy = Policy::read(s)?;
            let (decision, display) = policy.classify(&sql);
            if decision != Disposition::Review { return Err(Refused::Policy); }
            let viewport = s.query_editor_viewport().ok_or(Refused::Owner)?;
            let editor_tab = s.tabs.selected().ok_or(Refused::Owner)?.id;
            let (identity, revision) = s.sql.query_document_stamp();
            let p = Pending { viewport, owner, editor_tab, generation: s.query_generation,
                editor_identity: Rc::clone(identity), revision, selection: s.sql.selection().clone(),
                sql, terminator_preserved: false, opener: Opener::Editor, display };
            if !p.owns(s) { return Err(Refused::Draft); }
            Ok(Self(Some((p, proof, policy))))
        }

        pub(super) fn validate(&mut self, s: &AppState) -> Result<(), Refused> {
            let (p, old, policy) = self.0.take().ok_or(Refused::Consumed)?;
            if !p.same_focus_owner(s) { return Err(Refused::Owner); }
            if !p.owns(s) { return Err(Refused::Draft); }
            let fresh = plan(s, &p.owner)?;
            if fresh != old || fresh.bytes(s.sql.doc()) != Some(p.sql.as_str()) {
                return Err(Refused::Target);
            }
            let current = Policy::read(s)?;
            if current != policy || current.classify(&p.sql).0 != Disposition::Review {
                return Err(Refused::Policy);
            }
            Ok(())
        }

        pub(super) fn sql(&self) -> &str { self.0.as_ref().unwrap().0.sql.as_str() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sql_editor::SqlEditor, types::Section};
    use datazen_ui_api::{native_navigator_objects::Attachment, ColumnFilter, ColumnSort,
        ConnectionProfile, DesktopAdapter, NativeQueryDatabase, TablePage};
    use std::{cell::{Cell, RefCell}, ops::Range};

    const UNSAFE: &str = "UPDATE example SET v = 'review only'";
    const OTHER: &str = "DELETE FROM example";

    #[test]
    fn preference_only_exempts_after_authoritative_false_and_never_from_safe_mode() {
        assert!(disposition(UNSAFE, Some(false), None) == Disposition::Review);
        assert!(disposition(UNSAFE, Some(false), Some(false)) == Disposition::Issue);
        assert!(disposition(UNSAFE, Some(true), Some(false)) == Disposition::Block);
        assert!(disposition(UNSAFE, None, Some(false)) == Disposition::Block);
        assert!(disposition("SELECT 1", None, None) == Disposition::Issue);
        assert!(disposition("invalid sql", Some(false), Some(false)) == Disposition::Block);
        assert!(disposition("SELECT 1; SELECT 2", Some(false), Some(false)) == Disposition::Block);
    }

    type Calls = Rc<RefCell<Vec<(u32, String, NativeQueryDatabase, Attachment)>>>;
    struct Spy {
        calls: Calls, generation: Rc<Cell<u32>>, valid_parser: Rc<Cell<bool>>,
        largest_witness_knobs: Option<Rc<Cell<(bool, bool)>>>,
    }

    impl DesktopAdapter for Spy {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(vec![]) }
        fn read_table_page(&mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>) -> Result<TablePage, String> { panic!("unexpected read") }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("unexpected write")
        }
        fn supports_native_query_stop(&self) -> bool { true }
        fn read_native_safe_mode(&self) -> Result<bool, String> {
            Ok(self.largest_witness_knobs.as_ref().is_some_and(|values| values.get().0))
        }
        fn confirm_dangerous_execution(&self) -> Option<bool> {
            self.largest_witness_knobs.as_ref().map(|_| true)
        }
        fn editor_statement_ranges(&self, doc: &str) -> Option<Result<Vec<Range<usize>>, String>> {
            self.valid_parser.get().then(|| Ok(if doc == format!(" {UNSAFE}; SELECT 1;;") {
                let shifted = self.largest_witness_knobs.as_ref().is_some_and(|values| values.get().1);
                vec![usize::from(shifted)..UNSAFE.len()+1, UNSAFE.len()+2..doc.len()-2]
            } else if doc.is_empty() {
                vec![]
            } else if let Some((left, _)) = doc.split_once(';') {
                let mut ranges = vec![0..left.len()];
                if !doc[left.len() + 1..].trim().is_empty() {
                    ranges.push(left.len() + 1..doc.len());
                }
                ranges
            } else {
                vec![0..doc.len()]
            }))
        }
        fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
            Some(NativeQueryDatabase { connection_id: "review-fixture".into(), database: "main".into() })
        }
        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(Attachment {
                connection: "review-fixture".into(), generation: self.generation.get(), attachment_token: "synthetic".into(),
                engine: "sqlite".into(), quote_char: '"', default_database: Some("main".into()),
                object_kinds: vec![], object_databases: vec![], database_counts: false,
                relation_reads: false, batch_export: false, sqlite_csv_import: false,
                server_status: false, process_list: false, terminate_process: false,
            })
        }
        fn begin_owned_native_query(&mut self, tab: u32, _: u32, sql: String, target: NativeQueryDatabase,
            attachment: Option<Attachment>, script: bool) -> bool {
            assert!(!script);
            self.calls.borrow_mut().push((tab, sql, target, attachment.expect("exact attachment")));
            true
        }
    }

    fn fixture() -> (AppState, Calls, Rc<Cell<u32>>, Rc<Cell<bool>>, u32) {
        fixture_with_largest_policy(None)
    }

    fn fixture_with_largest_policy(policy: Option<Rc<Cell<(bool, bool)>>>)
        -> (AppState, Calls, Rc<Cell<u32>>, Rc<Cell<bool>>, u32) {
        let mut state = AppState::default();
        let calls = Calls::default();
        let generation = Rc::new(Cell::new(4));
        let valid = Rc::new(Cell::new(true));
        state.desktop = Box::new(Spy { calls: calls.clone(), generation: generation.clone(), valid_parser: valid.clone(), largest_witness_knobs: policy });
        state.desktop_connection = Some("review-fixture".into());
        state.active = Section::Workspace;
        let tab = state.open_query_tab("Review fixture").unwrap();
        state.sql = SqlEditor::from_doc(UNSAFE);
        (state, calls, generation, valid, tab)
    }

    fn token(s: &AppState) -> Rc<()> {
        s.query_editor_tabs.execution_review.pending.as_ref().unwrap().0.clone()
    }

    #[test]
    fn largest_model_review_revalidates_without_dispatch_or_current_fallback() {
        use largest_review_witness::{Refused, Witness};
        use super::super::largest_target::PlanRefusal;
        let policy = Rc::new(Cell::new((false, false)));
        let (mut s, calls, attachment, parser, _) = fixture_with_largest_policy(Some(policy.clone()));
        let sql = format!(" {UNSAFE}; SELECT 1;;");
        let end = sql.len();
        s.sql = SqlEditor::from_doc(sql.as_str());
        s.sql.set_main_selection(end, end);

        let mut exact = Witness::freeze(&s).unwrap();
        assert_eq!(exact.sql(), UNSAFE, "Largest is not the trailing Current target");
        assert_eq!(exact.validate(&s), Ok(()));
        assert_eq!(exact.validate(&s), Err(Refused::Consumed));
        let mut policy_changed = Witness::freeze(&s).unwrap();
        policy.set((true, false));
        assert_eq!(policy_changed.validate(&s), Err(Refused::Policy));
        policy.set((false, false));

        let mut changed_slot = Witness::freeze(&s).unwrap();
        policy.set((false, true));
        assert_eq!(changed_slot.validate(&s), Err(Refused::Target),
            "same payload does not match a different authoritative span");
        policy.set((false, false));

        let mut lost_parser = Witness::freeze(&s).unwrap();
        parser.set(false);
        assert_eq!(lost_parser.validate(&s), Err(Refused::Plan(PlanRefusal::Authority)));
        parser.set(true);

        let mut stale_route = Witness::freeze(&s).unwrap();
        attachment.set(5);
        assert_eq!(stale_route.validate(&s), Err(Refused::Owner));

        let mut stale_draft = Witness::freeze(&s).unwrap();
        s.sql.replace_range(end, end, " ");
        s.sql.replace_range(end, end + 1, "");
        s.sql.set_main_selection(end, end);
        assert_eq!(s.sql.doc(), sql);
        assert_eq!(stale_draft.validate(&s), Err(Refused::Draft));

        s.sql = SqlEditor::from_doc(" ".repeat(4097));
        assert!(matches!(Witness::freeze(&s), Err(Refused::Plan(PlanRefusal::Input))));
        assert!(calls.borrow().is_empty(), "even the exact positive witness must not dispatch");
    }

    #[test]
    fn production_current_dispatches_verified_bytes_to_spy_once_only_after_review() {
        let (mut s, calls, _, _, tab) = fixture();
        let mut tx = Tx::default();
        s.run_query_from(&mut tx, Opener::Toolbar);
        assert!(calls.borrow().is_empty());
        let cancelled = token(&s);
        s.finish_query_review(&mut tx, &cancelled, false);
        s.finish_query_review(&mut tx, &cancelled, true);
        assert!(calls.borrow().is_empty());

        s.run_query_from(&mut tx, Opener::Toolbar);
        let approved = token(&s);
        s.finish_query_review(&mut tx, &cancelled, true);
        assert!(s.query_review_pending());
        s.finish_query_review(&mut tx, &approved, true);
        s.finish_query_review(&mut tx, &approved, true);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, tab);
        assert_eq!(calls[0].1, UNSAFE);
        assert_eq!(calls[0].2.database, "main");
        assert_eq!(calls[0].3.generation, 4);
    }

    #[test]
    fn confirmation_refuses_identical_text_at_a_new_slot_or_document_revision() {
        let (mut s, calls, _, _, tab) = fixture();
        let mut tx = Tx::default();
        let doc = format!("{UNSAFE}; {UNSAFE}");
        let second = UNSAFE.len() + 2;
        s.sql = SqlEditor::from_doc(doc.as_str());

        s.sql.set_main_selection(0, UNSAFE.len());
        s.run_query_from(&mut tx, Opener::Editor);
        let old_slot = token(&s);
        s.sql.set_main_selection(second, doc.len());
        assert_eq!(s.sql.selected_text(), UNSAFE);
        s.finish_query_review(&mut tx, &old_slot, true);
        assert!(calls.borrow().is_empty(), "identical bytes at a different slot cannot be approved");

        s.run_query_from(&mut tx, Opener::Editor);
        let old_revision = token(&s);
        s.sql.replace_range(doc.len(), doc.len(), " ");
        s.sql.replace_range(doc.len(), doc.len() + 1, "");
        s.sql.set_main_selection(second, doc.len());
        assert_eq!(s.sql.doc(), doc);
        assert_eq!(s.sql.selected_text(), UNSAFE);
        s.finish_query_review(&mut tx, &old_revision, true);
        assert!(calls.borrow().is_empty(), "restoring exact bytes cannot revive a stale review");

        s.run_query_from(&mut tx, Opener::Editor);
        let fresh = token(&s);
        s.finish_query_review(&mut tx, &fresh, true);
        s.finish_query_review(&mut tx, &fresh, true);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1, "fresh matching review approves once");
        assert_eq!(calls[0].0, tab);
        assert_eq!(calls[0].1, UNSAFE);
        assert_eq!(calls[0].2.database, "main");
        assert_eq!(calls[0].3.generation, 4);
    }

    #[test]
    fn selection_review_holds_only_the_explicit_canonical_statement() {
        let (mut s, calls, _, _, _) = fixture();
        let mut tx = Tx::default();
        let lead = "SELECT 1; ";
        s.sql = SqlEditor::from_doc(format!("{lead}{UNSAFE}"));
        s.sql.set_main_selection(lead.len(), lead.len() + UNSAFE.len());
        s.run_query_from(&mut tx, Opener::Editor);
        let review = token(&s);
        assert!(calls.borrow().is_empty());
        assert_eq!(s.query_editor_tabs.execution_review.pending.as_ref().unwrap().1.sql, UNSAFE);
        s.finish_query_review(&mut tx, &review, true);
        assert_eq!(calls.borrow().as_slice()[0].1, UNSAFE);
    }

    #[test]
    fn sqlite_transaction_head_is_not_a_substring_or_trigger_body() {
        for input in [
            "BEGIN", "begin immediate transaction", "COMMIT /* ok */",
            "END TRANSACTION", "ROLLBACK TO SAVEPOINT [列表]",
            "SAVEPOINT \"named savepoint\"", "RELEASE SAVEPOINT 'name'",
            "\u{feff} /* lead */ -- covered\n\tBEGIN EXCLUSIVE",
        ] {
            assert!(authored_sqlite_transaction_control(input), "{input}");
        }
        for input in [
            "", "-- BEGIN", "/* BEGIN", "'BEGIN'", "\"BEGIN\"", "[BEGIN]",
            "BEGINNER", "BEGIN$foo", "BEGINé", "ROLLBACK_point", "# not SQLite trivia\nBEGIN",
            "SELECT 'BEGIN' /* END */", "SELECT [COMMIT] FROM log",
            "CREATE TEMP TRIGGER t AFTER INSERT ON x BEGIN SELECT 1; END",
            "EXPLAIN BEGIN", "START TRANSACTION", "WITH a AS (SELECT 'ROLLBACK') SELECT * FROM a",
        ] {
            assert!(!authored_sqlite_transaction_control(input), "{input}");
        }
    }

    #[test]
    fn attached_exact_current_and_selection_refuse_without_review_or_dispatch() {
        let (mut s, calls, _, valid_parser, _) = fixture();
        let mut tx = Tx::default();
        let generation = s.query_generation;
        for sql in ["/* leading comment */ BEGIN", "COMMIT", "END", "ROLLBACK TO current",
            "SAVEPOINT \"quoted name\"", "RELEASE current"] {
            s.sql = SqlEditor::from_doc(sql);
            s.run_query_from(&mut tx, Opener::Toolbar);
            assert_eq!(s.query_notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
            assert_eq!(s.query_generation, generation);
            assert!(!s.query_review_pending());
            assert!(calls.borrow().is_empty());
        }

        let lead = "SELECT 1; ";
        let selected = "BEGIN IMMEDIATE";
        s.sql = SqlEditor::from_doc(format!("{lead}{selected}"));
        s.sql.set_main_selection(lead.len(), lead.len() + selected.len());
        s.run_query_from(&mut tx, Opener::Editor);
        assert_eq!(s.query_notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
        assert_eq!(s.query_generation, generation);
        assert!(!s.query_review_pending());
        assert!(calls.borrow().is_empty());

        valid_parser.set(false);
        s.sql = SqlEditor::from_doc(selected);
        s.run_query();
        assert_ne!(s.query_notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
        assert_eq!(s.query_generation, generation);
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn copy_uses_only_the_live_frozen_selection_and_never_dispatches() {
        let (mut s, calls, attachment, _, _) = fixture();
        let mut tx = Tx::default();
        let lead = "SELECT 1; ";
        s.sql = SqlEditor::from_doc(format!("{lead}{UNSAFE}"));
        s.sql.set_main_selection(lead.len(), lead.len() + UNSAFE.len());
        s.run_query_from(&mut tx, Opener::Editor);
        let first = token(&s);
        let display = &s.query_editor_tabs.execution_review.pending.as_ref().unwrap().1.display;
        assert!(display.high_risk);
        assert_eq!(display.findings.as_slice(), ["query.editor.executionConfirm.findingUpdateNoWhere"]);
        let mut copied = Vec::new();
        s.with_query_review_sql(&first, |sql| copied.push(sql.to_owned()));
        assert_eq!(copied.as_slice(), [UNSAFE]);
        assert!(s.query_review_pending());
        s.finish_query_review(&mut tx, &first, false);
        s.run_query_from(&mut tx, Opener::Editor);
        let second = token(&s);
        s.with_query_review_sql(&first, |_| panic!("old dialog token copied"));
        attachment.set(5);
        s.with_query_review_sql(&second, |_| panic!("old SQL attachment copied"));
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn sqlite_select_with_transaction_words_still_dispatches_exactly_to_spy() {
        let (mut s, calls, _, _, _) = fixture();
        let sql = "/* COMMIT */ SELECT 'BEGIN', 'ROLLBACK'";
        s.sql = SqlEditor::from_doc(sql);
        s.run_query();
        assert!(!s.query_review_pending());
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, sql);
    }

    #[test]
    fn review_freezes_and_copies_only_the_terminator_inside_the_resolved_target() {
        for explicit_include in [None, Some(true), Some(false)] {
            let (mut s, calls, _, _, _) = fixture();
            let mut tx = Tx::default();
            let doc = format!("{UNSAFE} ;");
            s.sql = SqlEditor::from_doc(doc.as_str());
            if let Some(include) = explicit_include {
                s.sql.set_main_selection(0, if include { doc.len() } else { UNSAFE.len() });
            } else {
                s.sql.set_main_selection(doc.len(), doc.len());
            }

            s.run_query_from(&mut tx, Opener::Toolbar);
            let review = token(&s);
            let expected = if explicit_include == Some(false) { UNSAFE } else { doc.as_str() };
            let pending = &s.query_editor_tabs.execution_review.pending.as_ref().unwrap().1;
            assert_eq!(pending.sql, expected);
            s.with_query_review_sql(&review, |captured| assert_eq!(captured, expected));
            // Removing only the delimiter invalidates this exact review.
            s.sql.replace_range(doc.len() - 1, doc.len(), "");
            s.with_query_review_sql(&review, |_| panic!("stale bytes copied"));
            assert!(s.retire_stale_query_review(&mut tx));
            assert!(calls.borrow().is_empty());
        }
    }

    #[test]
    fn approved_resolved_terminator_payload_reaches_only_the_spy_once() {
        // No real adapter or database participates in any of these approvals.
        for explicit_include in [None, Some(true), Some(false)] {
            let (mut s, calls, _, _, tab) = fixture();
            let mut tx = Tx::default();
            let doc = format!("{UNSAFE} ;");
            let expected = if explicit_include == Some(false) { UNSAFE } else { doc.as_str() };
            s.sql = SqlEditor::from_doc(doc.as_str());
            if let Some(include) = explicit_include {
                s.sql.set_main_selection(0, if include { doc.len() } else { UNSAFE.len() });
            } else {
                s.sql.set_main_selection(doc.len(), doc.len());
            }
            s.run_query_from(&mut tx, Opener::Toolbar);
            assert!(calls.borrow().is_empty());
            let cancelled = token(&s);
            s.finish_query_review(&mut tx, &cancelled, false);
            s.finish_query_review(&mut tx, &cancelled, true);
            assert!(calls.borrow().is_empty());

            s.run_query_from(&mut tx, Opener::Toolbar);
            let approved = token(&s);
            s.finish_query_review(&mut tx, &cancelled, true);
            assert!(s.query_review_pending());
            assert!(calls.borrow().is_empty());
            s.finish_query_review(&mut tx, &approved, true);
            s.finish_query_review(&mut tx, &approved, true);
            let calls = calls.borrow();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, tab);
            assert_eq!(calls[0].1, expected);
            assert_eq!(calls[0].2.database, "main");
            assert_eq!(calls[0].3.generation, 4);
        }
    }

    #[test]
    fn projection_uses_authoritative_outer_boundary_not_inner_semicolons() {
        let raw = "UPDATE things SET text = 'inner;value' /* comment; */";
        let doc = format!("{raw};  ");
        let mut editor = SqlEditor::from_doc(doc.as_str());
        editor.set_main_selection(doc.len(), doc.len());
        let authoritative = |_: &str| Ok(vec![0..raw.len()]);
        assert_eq!(editor.sqlite_review_execution_text(authoritative).unwrap(), Some(format!("{raw};")));
        assert_eq!(editor.query_execution_text(|source| Some(authoritative(source))).unwrap(), Some(raw.to_owned()));
        editor.set_main_selection(0, raw.len());
        assert_eq!(editor.sqlite_review_execution_text(authoritative).unwrap(), Some(raw.to_owned()));
        // No successful framing: do not fall back to a lexical search or
        // infer a separator from the raw document.
        assert!(editor.sqlite_review_execution_text(|_| Err("no authoritative frame".into())).is_err());
    }

    #[test]
    fn editing_replacement_reconnect_and_missing_parser_do_not_issue() {
        let (mut s, calls, attachment, valid, _) = fixture();
        let mut tx = Tx::default();
        s.run_query();
        let stale = token(&s);
        s.sql.replace_range(0, UNSAFE.len(), OTHER);
        s.sql.replace_range(0, OTHER.len(), UNSAFE);
        s.finish_query_review(&mut tx, &stale, true);

        s.run_query();
        let stale = token(&s);
        s.sql = SqlEditor::from_doc(UNSAFE);
        s.finish_query_review(&mut tx, &stale, true);

        s.run_query();
        let stale = token(&s);
        attachment.set(5);
        s.finish_query_review(&mut tx, &stale, true);

        valid.set(false);
        s.run_query();
        assert!(!s.query_review_pending());
        assert!(calls.borrow().is_empty());
    }
    #[test]
    fn generic_owned_issue_does_not_arm_reviewed_read_only_modal() {
        let (mut s, calls, _, _, tab) = fixture();
        let owner = s.query_ask_owner().unwrap();
        s.issue_prepared_query(tab, "SELECT 1".into(), Some(owner), None);
        assert_eq!(calls.borrow().len(), 1);
        assert!(s.query_editor_tabs.execution_review.read_only_flight.is_none());
    }

    #[test]
    fn typed_read_only_page_is_bound_to_the_live_native_run_even_after_terminal() {
        let policy = Rc::new(Cell::new((false, false)));
        let (mut s, calls, _, _, tab) = fixture_with_largest_policy(Some(policy));
        s.run_query();
        assert_eq!(calls.borrow().len(), 1);
        let generation = s.query_generation;
        let AskOwner { target, attachment } = s.query_ask_owner().unwrap();
        let reason = || NativeQueryBlockReason::ReadOnly {
            editor_tab: tab, target: target.clone(), attachment: attachment.clone(),
        };
        s.deliver_host_job(datazen_ui_api::AdapterDelivery::QueryTerminal { generation });
        assert!(s.native_query.is_none());
        s.stage_query_read_only_receipt(generation.wrapping_sub(1), Some(reason()));
        assert!(!s.query_editor_tabs.execution_review.read_only_flight.as_ref().unwrap().delivered);
        s.deliver_host_job(datazen_ui_api::AdapterDelivery::QueryPage {
            generation,
            page: Err("the statement failed: SqlError".into()),
            execution_stats: None,
            artifact: None,
            native_block_reason: Some(reason()),
        });
        assert!(s.query_loading.is_none());
        let flight = s.query_editor_tabs.execution_review.read_only_flight.as_ref().unwrap();
        assert!(flight.delivered && flight.notice.owns(&s));
        assert_eq!(flight.notice.text_key(), READ_ONLY_NOTICE_TEXT);
        assert!(s.query_result_tabs.iter().any(|row| row.generation == Some(generation)
            && row.error_key == Some("query.nativeStatementRejected")));

        // A different focused context burns the single opportunity; another
        // result with the same generation cannot steal focus later.
        assert!(!s.settle_query_read_only_notice(&mut Tx::default()));
        s.stage_query_read_only_receipt(generation, Some(reason()));
        assert!(s.query_editor_tabs.execution_review.read_only_flight.is_none());
        assert!(!s.query_safety_notice_active());
    }

    #[test]
    fn foreign_read_only_receipt_and_same_tab_route_reentry_fail_closed() {
        let policy = Rc::new(Cell::new((false, false)));
        let (mut s, _, _, _, tab) = fixture_with_largest_policy(Some(policy.clone()));
        s.run_query();
        let generation = s.query_generation;
        let AskOwner { target, mut attachment } = s.query_ask_owner().unwrap();
        attachment.generation += 1;
        s.stage_query_read_only_receipt(generation, Some(NativeQueryBlockReason::ReadOnly {
            editor_tab: tab, target, attachment,
        }));
        assert!(s.query_editor_tabs.execution_review.read_only_flight.is_none());

        let (mut s, _, _, _, _) = fixture_with_largest_policy(Some(policy));
        s.run_query();
        assert!(s.query_editor_tabs.execution_review.read_only_flight.is_some());
        s.select(crate::types::Section::Connections);
        s.select(crate::types::Section::Workspace);
        assert!(s.query_editor_tabs.execution_review.read_only_flight.is_none());
    }

    #[test]
    fn exact_safe_mode_refusal_only_arms_one_owner_bound_informational_notice() {
        assert!(evaluate(UNSAFE, Some(true), Some(false)).1.proven_safe_mode_block);
        assert!(!evaluate(UNSAFE, None, Some(false)).1.proven_safe_mode_block);
        assert!(!evaluate("invalid sql", Some(true), Some(false)).1.proven_safe_mode_block);
        assert!(!evaluate("SELECT 1; SELECT 2", Some(true), Some(false)).1.proven_safe_mode_block);

        let policy = Rc::new(Cell::new((true, false)));
        let (mut s, calls, attachment, _, _) = fixture_with_largest_policy(Some(policy));
        let mut tx = Tx::default();
        let generation = s.query_generation;
        let original = s.sql.doc().to_owned();
        s.run_query_from(&mut tx, Opener::Toolbar);
        assert!(s.query_safety_notice_active());
        assert!(!s.query_review_pending());
        assert!(s.query_notice.is_none());
        let current = |s: &AppState| s.query_editor_tabs.execution_review.safe_notice.as_ref().unwrap().0.clone();
        let first = current(&s);
        s.run_query_from(&mut tx, Opener::Toolbar);
        assert!(Rc::ptr_eq(&first, &current(&s)));
        s.dismiss_safe_notice(&mut tx, &first);
        assert!(!s.query_safety_notice_active());

        s.run_query_from(&mut tx, Opener::Editor);
        let second = current(&s);
        s.dismiss_safe_notice(&mut tx, &first);
        assert!(Rc::ptr_eq(&second, &current(&s)));
        attachment.set(5);
        assert!(!s.query_safety_notice_active());
        assert!(s.retire_stale_query_review(&mut tx));
        assert!(s.query_editor_tabs.execution_review.safe_notice.is_none());
        assert!(calls.borrow().is_empty());
        assert_eq!(s.query_generation, generation);
        assert_eq!(s.sql.doc(), original);
    }

}
