//! Scope the ordinary Run Ask chooser to one mounted draft and live DB owner.
use std::{ops::Range, rc::Rc};

use datazen_ui_api::{native_navigator_objects::Attachment, NativeQueryDatabase};
use rune::{El, Tx};

use super::{OneShot, QueryEditorViewport};
use crate::{
    sql_editor::Selection,
    views::query::execution_strategy_ask_modal::{
        self as modal, ExecutionStrategyAction, ExecutionStrategyAskVm, StatementTargetVm,
    },
    AppState,
};

mod plan;
pub(crate) use plan::canonical_ranges;
use plan::{display_lines, entry, plan, supports_exact_ranges, Entry};

pub(crate) const RUN_KEY: &str = "sql-run";
pub(crate) const STRATEGY_KEY: &str = "editor-execution-strategy-button";
const CLOSE_KEY: &str = "execution-strategy-ask-modal-close";

#[derive(Clone, Copy)]
pub(crate) enum Opener {
    Toolbar,
    Editor,
    Results(u32),
}

#[derive(Default)]
pub(super) struct Ask {
    pub(super) enabled: bool,
    pending: OneShot<Pending>,
}

impl Ask {
    pub(super) fn clear(&mut self) {
        self.pending.clear();
    }
}

/// The physical SQL route and its exact attachment at chooser/bypass time.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AskOwner {
    pub(crate) attachment: Attachment,
    pub(crate) target: NativeQueryDatabase,
}

struct Pending {
    draft: QueryEditorViewport,
    owner: AskOwner,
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
            && s.query_ask_owner().as_ref() == Some(&self.owner)
    }

    fn owns(&self, s: &AppState) -> bool {
        self.same_focus_owner(s)
            && s.query_ask_enabled()
            && s.query_loading.is_none()
            && s.native_query.is_none()
            && s.sql.composition().is_none()
            && s.query_generation == self.generation
            && s.query_supports_ask_ranges()
            && s.sql.doc() == self.doc.as_str()
            && s.sql.selection() == &self.selection
    }

    fn vm(&self) -> ExecutionStrategyAskVm {
        ExecutionStrategyAskVm {
            open: true,
            current_statement: self.current.clone().and_then(|r| {
                let (from_line, to_line) = display_lines(&self.doc, r.clone())?;
                Some(StatementTargetVm {
                    sql: self.doc[r].trim().to_owned(),
                    from_line,
                    to_line,
                })
            }),
            statement_count: self.count,
            entire_script: self.doc.trim().to_owned(),
        }
    }
}

impl AppState {
    pub(crate) fn query_ask_owner(&self) -> Option<AskOwner> {
        if self.connect_loading.is_some() || !self.query_editor_matches_connection() {
            return None;
        }
        let attachment = self.desktop.native_navigator_objects_attachment()?;
        let default = self.desktop.native_from_catalog_target()?;
        if self.desktop_connection.as_deref() != Some(default.connection_id.as_str())
            || attachment.connection != default.connection_id
            || attachment.default_database.as_ref() != Some(&default.database)
        {
            return None;
        }
        let target = self.query_database_target().unwrap_or(default);
        (target.connection_id == attachment.connection).then_some(AskOwner { attachment, target })
    }

    fn query_supports_ask_ranges(&self) -> bool {
        self.desktop.supports_native_query_script()
            // This probes the existing pure resolver, not SQL execution.
            && supports_exact_ranges(self.desktop.editor_statement_ranges(""))
    }

    pub(crate) fn query_ask_available(&self) -> bool {
        self.query_ask_owner().is_some() && self.query_supports_ask_ranges()
    }

    pub(crate) fn query_ask_enabled(&self) -> bool {
        self.query_editor_tabs.execution_ask.enabled
    }

    pub(crate) fn toggle_query_ask(&mut self) {
        if (self.query_ask_enabled() || self.query_ask_available())
            && self.query_loading.is_none()
            && self.native_query.is_none()
            && self
                .query_editor_viewport()
                .is_some_and(|o| o.owns_current_query(self))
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
        if old.owns(self) {
            return false;
        }
        let restore = old.same_focus_owner(self) && ask_controls_focused(tx);
        let opener = old.opener;
        self.query_editor_tabs.execution_ask.clear();
        if restore {
            self.restore_ask_opener(tx, opener);
        }
        true
    }

    pub(crate) fn request_query_run_ask(&mut self, tx: &mut Tx, opener: Opener) {
        // A late Run racing a stale prompt must not start a new execution.
        if self.query_review_pending()
            || self.retire_stale_query_ask(tx)
            || self
                .query_editor_tabs
                .execution_ask
                .pending
                .current()
                .is_some()
        {
            return;
        }
        let draft = self
            .query_editor_viewport()
            .filter(|owner| owner.owns_current_query(self));
        let owner = self.query_ask_owner();
        let ready = draft.is_some()
            && owner.is_some()
            && self.query_supports_ask_ranges()
            && self.query_loading.is_none()
            && self.native_query.is_none()
            && self.sql.composition().is_none()
            && !self.database_row_er_foreground();
        match entry(self.query_ask_enabled(), ready) {
            Entry::Current => {
                self.run_query_from(tx, opener);
                return;
            }
            Entry::Refuse => return,
            Entry::Ask => {}
        }
        let (Some(draft), Some(owner)) = (draft, owner) else {
            return;
        };
        // Keep the existing single-selection restriction for ordinary Run.
        if self.sql.has_query_execution_selection() {
            self.run_query_ask_canonical(owner, tx, opener);
            return;
        }
        let doc = self.sql.doc().to_owned();
        let selection = self.sql.selection().clone();
        let ranges = match canonical_ranges(&doc, self.desktop.editor_statement_ranges(&doc)) {
            Ok(ranges) => ranges,
            Err(error) => {
                self.query_action_notice(error);
                return;
            }
        };
        let current = match plan(&doc, &ranges, selection.main().head) {
            Ok(Some(current)) => current,
            Ok(None) => {
                self.run_query_ask_canonical(owner, tx, opener);
                return;
            }
            Err(()) => return,
        };
        let pending = Pending {
            draft,
            owner,
            generation: self.query_generation,
            doc,
            selection,
            current,
            count: ranges.len() as u32,
            opener,
        };
        if !pending.owns(self) {
            return;
        }
        self.query_editor_tabs.execution_ask.pending.arm(pending);
        // Match React's initial dismiss control. Enter must not execute SQL
        // before the user explicitly focuses one of the execution choices.
        tx.focus(CLOSE_KEY, false);
    }

    fn finish_query_ask(&mut self, tx: &mut Tx, token: &Rc<()>, action: ExecutionStrategyAction) {
        let Some(p) = self.query_editor_tabs.execution_ask.pending.take(token) else {
            return;
        };
        if !p.owns(self) {
            if p.same_focus_owner(self) && ask_controls_focused(tx) {
                self.restore_ask_opener(tx, p.opener);
            }
            return;
        }
        self.restore_ask_opener(tx, p.opener);
        match action {
            ExecutionStrategyAction::Cancel => {}
            ExecutionStrategyAction::ExecuteCurrent => {
                let Some(r) = p.current else {
                    return;
                };
                let expected = p.doc[r].trim();
                let current = self.sql.query_execution_text(|doc| {
                    Some(canonical_ranges(
                        doc,
                        self.desktop.editor_statement_ranges(doc),
                    ))
                });
                if current.ok().flatten().as_deref() == Some(expected) {
                    self.run_query_ask_canonical(p.owner, tx, p.opener);
                }
            }
            ExecutionStrategyAction::ExecuteEntire => self.run_query_ask_script(p.owner),
        }
    }

    pub(super) fn restore_ask_opener(&mut self, tx: &mut Tx, opener: Opener) {
        match opener {
            Opener::Toolbar => {
                tx.focus(RUN_KEY, false);
            }
            Opener::Results(id) => {
                if self.selected_query_result == Some(id)
                    && self.result_grid.is_some()
                    && self.effective_result_view() == crate::types::ResultView::Table
                {
                    tx.focus("result-data-grid-scroll", false);
                }
            }
            Opener::Editor => {
                self.sql.focus();
                tx.focus("sql-editor-scroll", false);
            }
        }
    }
}

fn ask_controls_focused(tx: &Tx) -> bool {
    matches!(
        tx.focused(),
        Some(modal::CURRENT_KEY | modal::ENTIRE_KEY | modal::CANCEL_KEY)
    ) || tx.focused() == Some(CLOSE_KEY)
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((token, p)) = s.query_editor_tabs.execution_ask.pending.current() else {
        return;
    };
    if !p.owns(s) {
        return;
    }
    let token = Rc::clone(token);
    let action: modal::ExecutionStrategyActionFn<AppState> =
        Rc::new(move |s, tx, action| s.finish_query_ask(tx, &token, action));
    modal::build(&p.vm(), &Some(action), dark, layer);
}
