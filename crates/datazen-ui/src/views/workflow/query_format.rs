//! Focused Visual Query-step format. Pending requests never enter the draft
//! that gets cloned into panels or persisted.
use std::time::Duration;

use datazen_ui_api::native_sql_format::{
    trim_like_react, WorkflowFormatGeneration, WorkflowFormatRequest,
    NATIVE_SQL_FORMAT_MAX_INPUT_BYTES, NATIVE_SQL_FORMAT_MAX_OUTPUT_BYTES,
};
use rune::{KeyEvent, Tx};

use crate::{
    components::sql_editor::format_editor_document::{format_editor_output, project_lf},
    native_query_format::parse_format_chord,
    AppState,
};

use super::{
    page_model::{WorkflowEditorMode, WorkflowPanel},
    workflow_form::{WorkflowDraft, WorkflowQueryStepOwner, WorkflowStepDraft},
};

pub(super) fn owns_visual_query_step_keys(state: &AppState) -> bool {
    state.active == crate::Section::Workflows
        && matches!(state.active_workflow_panel(), Some(WorkflowPanel::Edit(edit))
            if edit.document.mode == WorkflowEditorMode::Visual)
        && state.workflow_confirm_request.is_none()
        && state.workflow_context_menu.is_none()
        && !state.workflow_add_dashboard.dialog.open
        && !state.connection_dialog_open
        && !state.import_dialog_open
}

const POLL_DELAY: Duration = Duration::from_millis(25);
const DRAFT_LIMIT: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct WorkflowFormatState {
    generation: u64,
    pending: Option<Pending>,
}

struct Pending {
    generation: WorkflowFormatGeneration,
    owner: WorkflowQueryStepOwner,
    row: usize,
    profile: String,
    deadline: f64,
}

fn valid_edge(doc: &str, edge: usize) -> bool {
    doc.is_char_boundary(edge)
        && !(edge > 0
            && doc.as_bytes().get(edge - 1) == Some(&b'\r')
            && doc.as_bytes().get(edge) == Some(&b'\n'))
}

fn format_profile<'a>(draft: &'a WorkflowDraft, step: &'a WorkflowStepDraft) -> Option<&'a str> {
    step.connection
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| draft.connection.as_deref())
        .filter(|id| !id.trim().is_empty())
}

impl AppState {
    pub(super) fn workflow_format_key(&mut self, row: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(shortcut) = self.desktop.workflow_format_shortcut() else {
            return false;
        };
        if !parse_format_chord(&shortcut).is_some_and(|chord| chord.matches_tx(ev, tx)) {
            return false;
        }
        if tx.key_repeat() {
            return true;
        }
        if !owns_visual_query_step_keys(self) {
            return false;
        }
        let draft = self.workflow_draft();
        let Some(step) = draft.steps.get(row) else {
            return false;
        };
        let edit = &step.sql;
        let (doc, anchor, head) = (&edit.text, edit.anchor, edit.focus);
        if !edit.focused
            || edit.is_composing()
            || doc.len() > DRAFT_LIMIT
            || !valid_edge(doc, anchor)
            || !valid_edge(doc, head)
        {
            return false;
        }
        let region = if anchor == head {
            doc.as_str()
        } else {
            &doc[anchor.min(head)..anchor.max(head)]
        };
        if region.len() > NATIVE_SQL_FORMAT_MAX_INPUT_BYTES {
            return false;
        }
        let projected = project_lf(region);
        let sql = trim_like_react(&projected);
        let Some(profile) = format_profile(draft, step).map(str::to_owned) else {
            return false;
        };
        if sql.is_empty() {
            return false;
        }
        let sql = sql.to_owned();
        let Some(owner) = WorkflowQueryStepOwner::capture(draft, row) else {
            return false;
        };
        let Some(next) = self.workflow_format.generation.checked_add(1) else {
            return false;
        };
        self.cancel_workflow_format_ui();
        self.workflow_format.generation = next;
        let generation = WorkflowFormatGeneration(next);
        if self
            .desktop
            .begin_workflow_format(WorkflowFormatRequest {
                generation,
                saved_profile_id: profile.clone(),
                sql,
            })
            .is_ok()
        {
            self.workflow_format.pending = Some(Pending {
                generation,
                owner,
                row,
                profile,
                deadline: tx.clock() + 3.0,
            });
            tx.wake_after(POLL_DELAY);
        }
        true
    }

    pub(super) fn workflow_format_field_changed(&mut self, row: usize) {
        if self
            .workflow_format
            .pending
            .as_ref()
            .is_some_and(|pending| pending.row == row)
        {
            self.cancel_workflow_format_ui();
        }
    }

    fn cancel_workflow_format_ui(&mut self) {
        if let Some(pending) = self.workflow_format.pending.take() {
            self.desktop.cancel_workflow_format(pending.generation);
        }
    }

    fn owns_pending_workflow_format(&self, pending: &Pending) -> bool {
        let draft = self.workflow_draft();
        owns_visual_query_step_keys(self)
            && pending.owner.owns(draft)
            && draft.steps.get(pending.row).is_some_and(|step| {
                step.sql.focused && format_profile(draft, step) == Some(pending.profile.as_str())
            })
        // The shortcut belongs to command admission, not delivery. Reading
        // it here could cancel an owned job because the host settings are
        // temporarily locked by that job. The worker revalidates options.
    }

    pub(crate) fn poll_workflow_format(&mut self, now: f64, tx: &mut Tx) -> bool {
        let Some(pending) = self.workflow_format.pending.as_ref() else {
            return false;
        };
        if now >= pending.deadline || !self.owns_pending_workflow_format(pending) {
            self.cancel_workflow_format_ui();
            return false;
        }
        let generation = pending.generation;
        let Some(delivery) = self
            .desktop
            .poll_workflow_format(generation)
            .filter(|delivery| delivery.generation == generation)
        else {
            tx.wake_after(POLL_DELAY);
            return false;
        };
        let Some(pending) = self.workflow_format.pending.take() else {
            return false;
        };
        if !self.owns_pending_workflow_format(&pending) {
            return false;
        }
        let Ok(formatted) = delivery.result else {
            return false;
        };
        if formatted.len() > NATIVE_SQL_FORMAT_MAX_OUTPUT_BYTES
            || trim_like_react(&formatted).is_empty()
        {
            return false;
        }
        let edit = &mut self.workflow_draft_mut().steps[pending.row].sql;
        let (from, to) = edit.range();
        let Some(update) = format_editor_output(
            &edit.text,
            from,
            to,
            edit.focus,
            project_lf(&formatted).into_owned(),
            NATIVE_SQL_FORMAT_MAX_OUTPUT_BYTES,
        ) else {
            return false;
        };
        edit.undo_group(|edit| {
            edit.set_selection(update.from, update.to);
            edit.insert(&update.insert);
            edit.set_selection(update.anchor, update.head);
        });
        true
    }
}
