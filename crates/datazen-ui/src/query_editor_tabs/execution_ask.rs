//! Scope the ordinary Run Ask chooser to one mounted draft and live DB owner.
use std::{ops::Range, rc::Rc};

use datazen_ui_api::{native_navigator_objects::Attachment, NativeQueryDatabase};
use rune::{El, Tx};

use super::QueryEditorViewport;
use crate::{
    sql_editor::Selection,
    views::query::execution_strategy_ask_modal::{
        self as modal, ExecutionStrategyAction, ExecutionStrategyAskVm, StatementTargetVm,
    },
    AppState,
};

mod plan;
use plan::{entry, plan, Entry, OneShot};
pub(crate) use plan::canonical_ranges;

pub(crate) const RUN_KEY: &str = "sql-run";
pub(crate) const STRATEGY_KEY: &str = "editor-execution-strategy-button";

#[derive(Clone, Copy)]
pub(crate) enum Opener { Toolbar, Editor }

#[derive(Default)]
pub(super) struct Ask {
    pub(super) enabled: bool,
    pending: OneShot<Pending>,
}

impl Ask {
    pub(super) fn clear(&mut self) { self.pending.clear(); }
}

struct Pending {
    draft: QueryEditorViewport,
    attachment: Attachment,
    target: NativeQueryDatabase,
    generation: u32,
    doc: String,
    selection: Selection,
    current: Option<Range<usize>>,
    count: u32,
    opener: Opener,
}

impl Pending {
    fn same_focus_owner(&self, s: &AppState) -> bool {
        self.draft.owns_current_query(s)
            && !s.database_row_er_foreground()
            && s.desktop.native_navigator_objects_attachment().as_ref() == Some(&self.attachment)
            && s.query_database_target().as_ref() == Some(&self.target)
    }

    fn owns(&self, s: &AppState) -> bool {
        self.same_focus_owner(s)
            && s.query_ask_enabled()
            && s.query_loading.is_none() && s.native_query.is_none()
            && s.sql.composition().is_none()
            && s.query_generation == self.generation
            && s.desktop.supports_native_query_script()
            && s.sql.doc() == self.doc.as_str()
            && s.sql.selection() == &self.selection
    }

    fn vm(&self) -> ExecutionStrategyAskVm {
        let line = |offset| self.doc[..offset].bytes().filter(|&b| b == b'\n').count() as u32 + 1;
        ExecutionStrategyAskVm {
            open: true,
            current_statement: self.current.clone().map(|r| StatementTargetVm {
                sql: self.doc[r.clone()].trim().to_owned(),
                from_line: line(r.start),
                to_line: line(r.end),
            }),
            statement_count: self.count,
            entire_script: self.doc.trim().to_owned(),
        }
    }
}

impl AppState {
    pub(crate) fn query_ask_available(&self) -> bool {
        self.desktop.supports_native_query_script()
            && self.desktop.native_navigator_objects_attachment().is_some()
            && self.query_database_target().is_some()
    }

    pub(crate) fn query_ask_enabled(&self) -> bool { self.query_editor_tabs.execution_ask.enabled }

    pub(crate) fn toggle_query_ask(&mut self) {
        if (self.query_ask_enabled() || self.query_ask_available())
            && self.query_loading.is_none() && self.native_query.is_none()
            && self.query_editor_viewport().is_some_and(|o| o.owns_current_query(self))
        {
            let next = !self.query_ask_enabled();
            self.query_editor_tabs.execution_ask.enabled = next;
            self.query_editor_tabs.execution_ask.clear();
        }
    }

    pub(crate) fn retire_stale_query_ask(&mut self, tx: &mut Tx) -> bool {
        let Some((_, old)) = self.query_editor_tabs.execution_ask.pending.current() else {
            return false;
        };
        if old.owns(self) { return false; }
        let restore = old.same_focus_owner(self) && ask_controls_focused(tx);
        let opener = old.opener;
        self.query_editor_tabs.execution_ask.clear();
        if restore { self.restore_ask_opener(tx, opener); }
        true
    }

    pub(crate) fn request_query_run_ask(&mut self, tx: &mut Tx, opener: Opener) {
        // A late Run racing a stale prompt must not start a new execution.
        if self.retire_stale_query_ask(tx) || self.query_editor_tabs.execution_ask.pending.current().is_some() {
            return;
        }
        let draft = self.query_editor_viewport().filter(|owner| owner.owns_current_query(self));
        let ready = draft.is_some() && self.query_ask_available()
            && self.query_loading.is_none() && self.native_query.is_none()
            && self.sql.composition().is_none() && !self.database_row_er_foreground();
        match entry(self.query_ask_enabled(), ready) {
            Entry::Current => { self.run_query(); return; }
            Entry::Refuse => return,
            Entry::Ask => {}
        }
        let (Some(draft), Some(attachment), Some(target)) = (
            draft, self.desktop.native_navigator_objects_attachment(), self.query_database_target(),
        ) else { return; };
        // Keep the existing single-selection restriction for ordinary Run.
        if self.sql.selection().ranges().iter().any(|r| r.from() < r.to()) {
            self.run_query_ask_canonical();
            return;
        }
        let doc = self.sql.doc().to_owned();
        let selection = self.sql.selection().clone();
        let ranges = match canonical_ranges(&doc, self.desktop.editor_statement_ranges(&doc)) {
            Ok(ranges) => ranges,
            Err(error) => { self.query_action_notice(error); return; }
        };
        let current = match plan(&doc, &ranges, selection.main().head) {
            Ok(Some(current)) => current,
            Ok(None) => { self.run_query_ask_canonical(); return; }
            Err(()) => return,
        };
        let pending = Pending { draft, attachment, target, generation: self.query_generation,
            doc, selection, current, count: ranges.len() as u32, opener };
        if !pending.owns(self) { return; }
        let focus = if pending.current.is_some() { modal::CURRENT_KEY } else { modal::ENTIRE_KEY };
        self.query_editor_tabs.execution_ask.pending.arm(pending);
        tx.focus(focus, false);
    }

    fn finish_query_ask(&mut self, tx: &mut Tx, token: &Rc<()>, action: ExecutionStrategyAction) {
        let Some(p) = self.query_editor_tabs.execution_ask.pending.take(token) else { return; };
        if !p.owns(self) {
            if p.same_focus_owner(self) && ask_controls_focused(tx) { self.restore_ask_opener(tx, p.opener); }
            return;
        }
        self.restore_ask_opener(tx, p.opener);
        match action {
            ExecutionStrategyAction::Cancel => {}
            ExecutionStrategyAction::ExecuteCurrent => {
                let Some(r) = p.current else { return; };
                let expected = p.doc[r].trim();
                let current = self.sql.query_execution_text(|doc| {
                    Some(canonical_ranges(doc, self.desktop.editor_statement_ranges(doc)))
                });
                if current.ok().flatten().as_deref() == Some(expected) {
                    self.run_query_ask_canonical();
                }
            }
            ExecutionStrategyAction::ExecuteEntire => self.run_query_script(),
        }
    }

    fn restore_ask_opener(&mut self, tx: &mut Tx, opener: Opener) {
        match opener {
            Opener::Toolbar => { tx.focus(RUN_KEY, false); }
            Opener::Editor => {
                self.sql.focus();
                tx.focus("sql-editor-scroll", false);
            }
        }
    }
}

fn ask_controls_focused(tx: &Tx) -> bool {
    matches!(tx.focused(), Some(modal::CURRENT_KEY | modal::ENTIRE_KEY | modal::CANCEL_KEY))
        || tx.focused() == Some("execution-strategy-ask-modal-close")
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((token, p)) = s.query_editor_tabs.execution_ask.pending.current() else { return; };
    if !p.owns(s) { return; }
    let token = Rc::clone(token);
    let action: modal::ExecutionStrategyActionFn<AppState> =
        Rc::new(move |s, tx, action| s.finish_query_ask(tx, &token, action));
    modal::build(&p.vm(), &Some(action), dark, layer);
}
