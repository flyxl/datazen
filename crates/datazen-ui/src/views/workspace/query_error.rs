//! The mounted query failure surface, using the migrated QueryErrorPanel.

use crate::{components::query::QueryErrorPanel, i18n::t, AppState};
use rune::{col, El};

pub(super) fn view(
    state: &AppState,
    result_tab: u32,
    error_key: &'static str,
    copied: bool,
    error_message: Option<&str>,
    dark: bool,
) -> El {
    let message = error_message.unwrap_or_else(|| t(error_key));
    let mut panel = QueryErrorPanel::new(&message).copied(copied).on_copy_tx(
        move |state: &mut AppState, tx| {
            state.mark_query_error_copied(result_tab, tx.clock());
        },
    );
    if state.has_query_error_chat_context(result_tab) {
        panel = panel.on_ask_in_chat(move |state: &mut AppState| {
            state.open_query_error_chat_draft(result_tab);
        });
    }
    let diagnosis_context = state.query_error_diagnosis_context(result_tab);
    let diagnosis_available = state.desktop.supports_native_query_diagnosis()
        && diagnosis_context.as_ref().is_some_and(|context| {
            matches!(context, datazen_ui_api::QueryActionBuildResult::Success(_))
        });
    if diagnosis_available {
        panel = panel
            .on_explain(move |state: &mut AppState| {
                state.open_query_error_diagnosis(result_tab);
            })
            .on_fix_sql(move |state: &mut AppState| {
                state.open_query_error_diagnosis(result_tab);
            });
    }
    if crate::app::dropped_sql::can_retry(state) {
        panel = panel
            .retry_key("query-dropped-sql-retry-open")
            .on_retry(crate::app::dropped_sql::open_retry);
    } else if state.can_retry_query_error(result_tab) {
        panel = panel
            .retry_key("query-error-retry-open")
            .on_retry(move |state: &mut AppState| state.open_query_error_retry(result_tab));
    }
    let mut content = col()
        .key("result-workspace-error")
        .w_full()
        .px(16.0)
        .py(14.0)
        .child(panel.build(dark));
    if state.query_error_diagnosis.visible_for == Some(result_tab) {
        if let Some(context) = diagnosis_context {
            let diagnosis = crate::components::ai::DiagnosisPanel::new(
                &state.query_error_diagnosis.panel,
                &context,
            )
            .on_diagnose(move |state: &mut AppState, _request| {
                state.start_query_error_diagnosis(result_tab);
            })
            .on_apply_sql(move |state: &mut AppState, sql| {
                state.apply_query_error_diagnosis_sql(result_tab, sql);
            })
            .clear_diagnosis(|state: &mut AppState| state.clear_query_error_diagnosis())
            .on_close(|state: &mut AppState| state.close_query_error_diagnosis())
            .on_open_settings(|state: &mut AppState| state.open_settings(Some("ai")));
            content = content.child(diagnosis.build(dark));
        }
    }
    content
}
