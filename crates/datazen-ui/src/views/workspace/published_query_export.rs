use crate::components::query::query_artifact_export::{
    ArtifactExportReceipt, ArtifactExportState, QueryArtifactExport, QueryResultArtifacts,
    ResultCompleteness,
};
use crate::{i18n::t, state_def::QueryResultTab, ui::confirm_dialog::ConfirmDialog, AppState};
use datazen_ui_api::AdapterJob;
use rune::{El, FileDialogOptions, Tx};

fn active(state: &AppState) -> Option<&QueryResultTab> {
    let id = state.selected_query_result?;
    state.query_result_tabs.iter().find(|tab| tab.id == id)
}

fn active_mut(state: &mut AppState) -> Option<&mut QueryResultTab> {
    let id = state.selected_query_result?;
    state.query_result_tabs.iter_mut().find(|tab| tab.id == id)
}

pub(super) fn mount(state: &AppState, dark: bool) -> Option<El> {
    static IDLE: ArtifactExportState = ArtifactExportState {
        busy: false,
        saved: false,
        error: None,
    };
    let tab = active(state)?;
    let artifacts = match &tab.published_results {
        Some(published) => QueryResultArtifacts {
            execution_id: published.execution_id.clone(),
            artifact_ids: published.artifact_ids.clone(),
            result_completeness: if published.truncated {
                ResultCompleteness::Truncated
            } else {
                ResultCompleteness::Complete
            },
        },
        _ => {
            let source = tab.artifact.as_ref()?;
            QueryResultArtifacts {
                execution_id: source.execution_id.clone(),
                artifact_ids: vec![source.artifact_id.clone()],
                result_completeness: ResultCompleteness::Complete,
            }
        }
    };
    Some(
        QueryArtifactExport::new(
            artifacts,
            |state| active(state).map_or(&IDLE, |tab| &tab.published_export),
            |state| active_mut(state).is_some_and(|tab| tab.published_export.begin_export()),
        )
        .on_export(choose_destination)
        .build(state, dark),
    )
}

fn choose_destination(state: &mut AppState, artifact_id: String, tx: &mut Tx) {
    let Some(tab) = active_mut(state) else { return };
    if !has_artifact(tab, &artifact_id) {
        tab.published_export
            .finish_export(&ArtifactExportReceipt::Cancelled);
        return;
    }
    if tab
        .published_results
        .as_ref()
        .is_some_and(|results| results.truncated)
    {
        tab.published_export_review = Some(artifact_id);
        return;
    }
    let result_id = tab.id;
    save_to_picker(result_id, artifact_id, false, tx);
}

pub(super) fn dialog(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(tab) = active(state) else { return };
    if tab.published_export_review.is_none() {
        return;
    }
    let result_id = tab.id;
    ConfirmDialog::<AppState>::new(
        "published-query-export-confirm",
        t("query.artifactExport.action"),
        t("query.artifactExport.partial"),
    )
    .desktop_warning_style()
    .confirm_label(t("export.export"))
    .on_confirm_tx(move |state, tx| resolve_review(state, result_id, true, tx))
    .on_cancel_tx(move |state, tx| resolve_review(state, result_id, false, tx))
    .build(dark, layer);
}

fn resolve_review(state: &mut AppState, id: u32, confirmed: bool, tx: &mut Tx) {
    let Some(tab) = active_mut(state).filter(|tab| tab.id == id) else {
        return;
    };
    let Some(artifact_id) = tab.published_export_review.take() else {
        return;
    };
    if confirmed && has_artifact(tab, &artifact_id) {
        save_to_picker(id, artifact_id, true, tx);
    } else {
        tab.published_export
            .finish_export(&ArtifactExportReceipt::Cancelled);
    }
}

fn save_to_picker(result_id: u32, artifact_id: String, partial_confirmed: bool, tx: &mut Tx) {
    let picker = FileDialogOptions {
        title: t("query.artifactExport.action").to_owned(),
        file_name: Some("result.jsonl".into()),
        ..Default::default()
    }
    .filter("JSON Lines", &["jsonl"]);
    tx.save_file(picker, move |state: &mut AppState, response, _tx| {
        let Some(tab) = state.retained_query_result_mut(result_id) else {
            return;
        };
        if !has_artifact(tab, &artifact_id) {
            tab.published_export
                .finish_export(&ArtifactExportReceipt::Cancelled);
            return;
        }
        let accepted = match response {
            Ok(Some(destination)) => {
                state
                    .desktop
                    .begin_job(AdapterJob::SavePublishedQueryArtifact {
                        partial_confirmed,
                        result_id,
                        artifact_id,
                        destination,
                    })
            }
            Ok(None) => {
                tab.published_export
                    .finish_export(&ArtifactExportReceipt::Cancelled);
                return;
            }
            Err(_) => false,
        };
        if !accepted {
            if let Some(tab) = state.retained_query_result_mut(result_id) {
                tab.published_export
                    .fail_export(t("query.artifactExport.failed"));
            }
        }
    });
}

fn has_artifact(tab: &QueryResultTab, id: &str) -> bool {
    tab.published_results
        .as_ref()
        .is_some_and(|results| results.artifact_ids.iter().any(|artifact| artifact == id))
        || tab
            .artifact
            .as_ref()
            .is_some_and(|source| source.artifact_id == id)
}

pub(crate) fn finish(state: &mut AppState, result_id: u32, result: Result<(String, u64), String>) {
    let Some(tab) = state.retained_query_result_mut(result_id) else {
        return;
    };
    match result {
        Ok((artifact_id, byte_length)) if has_artifact(tab, &artifact_id) => tab
            .published_export
            .finish_export(&ArtifactExportReceipt::Saved {
                artifact_id,
                byte_length,
            }),
        Err(error) => tab.published_export.fail_export(error),
        _ => tab
            .published_export
            .finish_export(&ArtifactExportReceipt::Cancelled),
    }
}
