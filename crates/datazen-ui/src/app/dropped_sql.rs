//! Bind asynchronous file reads to the worksheet that received the drop.
use std::{path::PathBuf, sync::mpsc, time::Duration};

use datazen_ui_api::{NativeQueryDatabase, NativeQueryToolTarget, TabKind};
use rune::Tx;

use crate::{state_def::AppState, types::Section};

pub(crate) struct Retry {
    owner: Owner,
    selection: crate::sql_editor::Selection,
    generation: u32,
    script: bool,
}

const POLL: Duration = Duration::from_millis(35);

#[derive(PartialEq, Eq)]
pub(crate) struct Owner {
    tab: u32,
    revision: u64,
    target: NativeQueryToolTarget,
    database: Option<NativeQueryDatabase>,
}

pub(crate) struct Pending {
    owner: Owner,
    result: mpsc::Receiver<Result<String, String>>,
}

fn owner(state: &AppState) -> Option<Owner> {
    if state.active != Section::Workspace
        || state.connect_loading.is_some()
        || state.sql.composition().is_some()
        || state.app_approval_active()
    {
        return None;
    }
    let tab = state
        .tabs
        .selected()
        .filter(|tab| tab.kind == TabKind::Query)?;
    Some(Owner {
        tab: tab.id,
        revision: state.sql.revision(),
        target: state.desktop.native_query_tool_target()?,
        database: state.query_database_target(),
    })
}

pub(crate) fn mark_run(state: &mut AppState, generation: u32, script: bool) {
    state.dropped_sql_retry = owner(state)
        .filter(|owner| state.dropped_sql_document.as_ref() == Some(owner))
        .map(|owner| Retry {
            owner,
            selection: state.sql.selection().clone(),
            generation,
            script,
        });
}

pub(crate) fn owns_script_failure(state: &AppState, generation: u32) -> bool {
    state.dropped_sql_retry.as_ref().is_some_and(|proof| {
        proof.script
            && proof.generation == generation
            && owner(state).as_ref() == Some(&proof.owner)
    })
}

pub(crate) fn can_retry(state: &AppState) -> bool {
    let Some(proof) = &state.dropped_sql_retry else {
        return false;
    };
    state.native_query.is_none()
        && state.query_loading.is_none()
        && owner(state).as_ref() == Some(&proof.owner)
        && (proof.script || state.sql.selection() == &proof.selection)
        && state
            .selected_query_result
            .and_then(|id| state.query_result_tabs.iter().find(|tab| tab.id == id))
            .is_some_and(|tab| {
                tab.generation == Some(proof.generation)
                    && tab.error_key == Some("query.nativeStatementRejected")
            })
}

pub(crate) fn open_retry(state: &mut AppState) {
    if can_retry(state) {
        state.dropped_sql_retry_confirm = true;
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) {
    use crate::{
        i18n::t,
        ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    };
    if !state.dropped_sql_retry_confirm || !can_retry(state) {
        return;
    }
    ConfirmDialog::new(
        "query-dropped-sql-retry",
        t("query.retry"),
        t("query.retryConfirm"),
    )
    .kind(ConfirmKind::Info)
    .confirm_label(t("query.retry"))
    .desktop_layout()
    .on_cancel_tx(|state: &mut AppState, tx| {
        state.dropped_sql_retry_confirm = false;
        tx.focus("query-dropped-sql-retry-open", true);
    })
    .on_confirm_tx(|state: &mut AppState, tx| {
        let confirmed = std::mem::take(&mut state.dropped_sql_retry_confirm);
        if confirmed && can_retry(state) {
            if state
                .dropped_sql_retry
                .as_ref()
                .is_some_and(|proof| proof.script)
            {
                state.run_query_script();
            } else {
                state.run_query_from(tx, crate::query_editor_tabs::execution_ask::Opener::Editor);
            }
        }
    })
    .build(dark, layer);
}

pub(crate) fn drop_files(state: &mut AppState, files: &[PathBuf], tx: &mut Tx) {
    let Some(owner) = owner(state) else { return };
    state.dropped_sql = None;
    let [path] = files else {
        state.query_action_notice("Drop one SQL file at a time.");
        return;
    };
    match state.desktop.read_dropped_sql(path.clone()) {
        Ok(result) => {
            state.dropped_sql = Some(Pending { owner, result });
            tx.wake_after(POLL);
        }
        Err(error) => state.query_action_notice(error),
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let expired = state.dropped_sql_retry_confirm && !can_retry(state);
    if expired {
        state.dropped_sql_retry_confirm = false;
    }
    let Some(pending) = state.dropped_sql.as_ref() else {
        return expired;
    };
    if owner(state).as_ref() != Some(&pending.owner) {
        state.dropped_sql = None;
        return true;
    }
    let result = match pending.result.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => {
            tx.wake_after(POLL);
            return false;
        }
        Err(mpsc::TryRecvError::Disconnected) => Err("Could not read the dropped SQL file.".into()),
    };
    state.dropped_sql = None;
    match result {
        Ok(sql) if !sql.trim().is_empty() => {
            let end = state.sql.doc().len();
            state.sql.set_main_caret(end);
            let insertion = if end == 0 { sql } else { format!("\n\n{sql}") };
            state.insert_snippet_sql(&insertion);
            state.dropped_sql_document = owner(state);
            state.sql.focus();
            tx.focus("sql-editor-scroll", false);
        }
        Ok(_) => state.query_action_notice("The dropped SQL file is empty."),
        Err(error) => state.query_action_notice(error),
    }
    true
}
