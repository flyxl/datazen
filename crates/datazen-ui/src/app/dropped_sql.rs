use std::{path::PathBuf, sync::mpsc, time::Duration};

use datazen_ui_api::{NativeQueryDatabase, NativeQueryToolTarget};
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
        || state.connection.connect_loading.is_some()
        || state.query.active_editor.sql.composition().is_some()
        || state.app_approval_active()
    {
        return None;
    }
    let tab = state.tabs.selected_query()?;
    Some(Owner {
        tab: tab.id,
        revision: state.query.active_editor.sql.revision(),
        target: state.desktop.native_query_tool_target()?,
        database: state.query_database_target(),
    })
}

pub(crate) fn mark_run(state: &mut AppState, generation: u32, script: bool) {
    state.query.dropped_sql_retry = owner(state)
        .filter(|owner| state.query.dropped_sql_document.as_ref() == Some(owner))
        .map(|owner| Retry {
            owner,
            selection: state.query.active_editor.sql.selection().clone(),
            generation,
            script,
        });
}

pub(crate) fn can_retry(state: &AppState) -> bool {
    let Some(proof) = &state.query.dropped_sql_retry else {
        return false;
    };
    state.query.native_query.is_none()
        && state.query.query_loading.is_none()
        && owner(state).as_ref() == Some(&proof.owner)
        && (proof.script || state.query.active_editor.sql.selection() == &proof.selection)
        && state.query.active_editor.results.selected().is_some_and(|tab| {
            tab.generation == Some(proof.generation)
                && tab.error_key == Some("query.nativeStatementRejected")
        })
}

pub(crate) fn open_retry(state: &mut AppState) {
    if can_retry(state) {
        state.query.dropped_sql_retry_confirm = true;
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<rune::El>) {
    use crate::{
        i18n::t,
        ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    };
    if !state.query.dropped_sql_retry_confirm || !can_retry(state) {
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
        state.query.dropped_sql_retry_confirm = false;
        tx.focus("query-dropped-sql-retry-open", true);
    })
    .on_confirm_tx(|state: &mut AppState, tx| {
        let confirmed = std::mem::take(&mut state.query.dropped_sql_retry_confirm);
        if confirmed && can_retry(state) {
            if state
                .query.dropped_sql_retry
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
    state.query.dropped_sql = None;
    let [path] = files else {
        state.query_action_notice("Drop one SQL file at a time.");
        return;
    };
    match state.desktop.read_dropped_sql(path.clone()) {
        Ok(result) => {
            state.query.dropped_sql = Some(Pending { owner, result });
            tx.wake_after(POLL);
        }
        Err(error) => state.query_action_notice(error),
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let expired = state.query.dropped_sql_retry_confirm && !can_retry(state);
    if expired {
        state.query.dropped_sql_retry_confirm = false;
    }
    let Some(pending) = state.query.dropped_sql.as_ref() else {
        return expired;
    };
    if owner(state).as_ref() != Some(&pending.owner) {
        state.query.dropped_sql = None;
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
    state.query.dropped_sql = None;
    match result {
        Ok(sql) if !sql.trim().is_empty() => {
            let end = state.query.active_editor.sql.doc().len();
            state.query.active_editor.sql.set_main_caret(end);
            let insertion = if end == 0 { sql } else { format!("\n\n{sql}") };
            state.insert_snippet_sql(&insertion);
            state.query.dropped_sql_document = owner(state);
            state.query.active_editor.sql.focus();
            tx.focus("sql-editor-scroll", false);
        }
        Ok(_) => state.query_action_notice("The dropped SQL file is empty."),
        Err(error) => state.query_action_notice(error),
    }
    true
}
