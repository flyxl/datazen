//! Validate/commit/retry the exact saved report edit and verify its result.
use super::*;

impl AppState {
    pub(super) fn save_widget_title_edit(&mut self, serial: u64, tx: &mut Tx) {
        let edit = &mut self.native_dashboard_selection.widget_edit;
        if edit.serial != serial {
            return;
        }
        let Some(mut draft) = edit.draft.take() else {
            return;
        };
        if draft.settings.as_ref().is_some_and(|settings| {
            settings
                .request(draft.lease.clone(), draft.presentation.is_some())
                .is_none()
        }) || (draft.settings.is_none() && !draft.can_save())
        {
            edit.draft = Some(draft);
            return;
        }
        if !self.widget_edit_is_current(&draft) {
            self.keep_failed_edit(draft, "dashboard.nativeWidgetTitleStale", tx);
            return;
        }
        if draft.failure.is_some() {
            self.desktop
                .release_native_dashboard_widget_title(draft.lease.clone());
            match self
                .desktop
                .prepare_native_dashboard_widget_title(draft.target.clone())
            {
                Ok(prepared) if prepared.title == draft.original_title => {
                    draft.lease = prepared.lease_id
                }
                Ok(prepared) => {
                    self.desktop
                        .release_native_dashboard_widget_title(prepared.lease_id);
                    self.keep_failed_edit(draft, "dashboard.nativeWidgetTitleStale", tx);
                    return;
                }
                Err(error) => {
                    self.keep_failed_edit(draft, error_key(error), tx);
                    return;
                }
            }
        }

        if let Some(request) = draft.settings.as_ref().and_then(|settings| {
            settings.request(draft.lease.clone(), draft.presentation.is_some())
        }) {
            let retained = draft.presentation.is_some();
            let execution_changed = request.sql != request.original_sql
                || draft
                    .settings
                    .as_ref()
                    .is_some_and(report_settings::Settings::execution_settings_changed);
            match self.desktop.commit_native_dashboard_report_edit(request) {
                Ok(saved) => {
                    self.return_title_focus(&draft, tx);
                    if saved.enabled && (!retained || execution_changed) {
                        self.refresh_edited_report(&draft.target, saved.workflow_id);
                    }
                }
                Err(Error::Refused) => {
                    self.keep_failed_edit(draft, "dashboard.widgetEditSaveFailed", tx)
                }
                Err(Error::Unavailable | Error::PersistFailed) => {
                    self.keep_failed_edit(draft, "dashboard.widgetEditSaveFailed", tx)
                }
                Err(error) => self.keep_failed_edit(draft, error_key(error), tx),
            }
            return;
        }
        let title = draft.title.text.trim();
        let failure = if let Some(p) = &draft.presentation {
            use datazen_ui_api::NativeDashboardQueryChartConfigOutcome as Saved;
            use datazen_ui_api::NativeDashboardQueryChartConfigUpdateError as SaveError;
            match self.desktop.commit_retained_dashboard_presentation(
                draft.lease.clone(),
                title,
                &p.config,
                p.display,
            ) {
                Ok(Saved::Updated { revision } | Saved::Unchanged { revision }) => {
                    let verified = self.current_widget_title(&draft.target).as_deref()
                        == Some(title)
                        && self
                            .desktop
                            .read_native_dashboard_query_chart(
                                &draft.target.board_id,
                                &draft.target.widget_id,
                                &draft.target.workflow_id,
                            )
                            .is_ok_and(|chart| {
                                chart.config_revision.as_ref() == Some(&revision)
                                    && chart.config == p.config
                                    && chart.preferred_display == p.display
                            });
                    (!verified).then_some("dashboard.nativeWidgetTitleUnverified")
                }
                Err(SaveError::Stale) => Some("dashboard.nativeWidgetTitleStale"),
                Err(SaveError::InvalidConfig) => Some("dashboard.displayInvalidAxes"),
                Err(_) => Some("dashboard.widgetEditSaveFailed"),
            }
        } else {
            match self
                .desktop
                .commit_native_dashboard_widget_title(draft.lease.clone(), title)
            {
                Ok(Outcome::Updated | Outcome::Unchanged) => {
                    (self.current_widget_title(&draft.target).as_deref() != Some(title))
                        .then_some("dashboard.nativeWidgetTitleUnverified")
                }
                Err(Error::InvalidTitle) => {
                    draft.invalid = true;
                    self.native_dashboard_selection.widget_edit.draft = Some(draft);
                    return;
                }
                Err(Error::Unavailable | Error::PersistFailed) => {
                    Some("dashboard.widgetEditSaveFailed")
                }
                Err(error) => Some(error_key(error)),
            }
        };
        if let Some(failure) = failure {
            self.keep_failed_edit(draft, failure, tx);
        } else {
            self.return_title_focus(&draft, tx);
        }
    }

    fn refresh_edited_report(&mut self, target: &Target, workflow_id: String) {
        if matches!(target.source, Source::QueryChart { .. }) {
            self.refresh_query_chart(datazen_ui_api::NativeDashboardQueryRefresh {
                epoch: 0,
                board_id: target.board_id.clone(),
                widget_id: target.widget_id.clone(),
                workflow_id,
            });
        } else if let Ok(Some(board)) = self.desktop.read_native_dashboard(&target.board_id) {
            if let Some(native_id) = board.widgets.iter().find_map(|widget| match widget.source {
                NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
                    if widget.id == target.widget_id && widget.workflow_id == workflow_id =>
                {
                    Some(native_id)
                }
                _ => None,
            }) {
                self.refresh_saved_dashboard_sql(native_id);
            }
        }
    }

    fn keep_failed_edit(&mut self, mut draft: Draft, message: &'static str, tx: &mut Tx) {
        draft.failure = Some(message);
        if let Some(p) = draft.presentation.as_mut() {
            p.open = None;
        }
        self.native_dashboard_selection.widget_edit.draft = Some(draft);
        tx.focus(SAVE, tx.by_keys() || tx.focus_visible());
    }
}

pub(super) fn error_key(error: Error) -> &'static str {
    match error {
        Error::Stale => "dashboard.nativeWidgetTitleStale",
        Error::InvalidTitle => "dashboard.nativeWidgetTitleInvalid",
        Error::Unsupported | Error::Refused => "dashboard.nativeWidgetTitleUnavailable",
        Error::Unavailable | Error::PersistFailed => "dashboard.nativeWidgetTitleUnverified",
    }
}
