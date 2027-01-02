//! Prepare and release one exact title-editor lease; return focus to its owner.
use super::*;

impl AppState {
    pub(super) fn open_widget_title_edit(&mut self, target: &Target, rendered: &str, tx: &mut Tx) {
        if !self.native_dashboard_rename_available()
            || self.native_dashboard_selection.rename.is_active()
            || !self.native_dashboard_selection.admits_query_history()
        {
            return;
        }
        if self.current_widget_title(target).as_deref() != Some(rendered) {
            return;
        }
        let Some(serial) = self
            .native_dashboard_selection
            .widget_edit
            .serial
            .checked_add(1)
        else {
            return;
        };
        let prepared = match self
            .desktop
            .prepare_native_dashboard_widget_title(target.clone())
        {
            Ok(prepared) => prepared,
            Err(error) => {
                self.native_dashboard_selection.widget_edit.feedback =
                    Some((target.board_id.clone(), error_key(error)));
                return;
            }
        };
        if rendered != prepared.title {
            self.desktop
                .release_native_dashboard_widget_title(prepared.lease_id);
            self.native_dashboard_selection.widget_edit.feedback =
                Some((target.board_id.clone(), "dashboard.nativeWidgetTitleStale"));
            return;
        }
        let presentation = if let Source::QueryChart { expected } = &target.source {
            self.desktop
                .supports_retained_dashboard_presentation_edit()
                .then(|| {
                    self.desktop
                        .read_native_dashboard_query_chart(
                            &target.board_id,
                            &target.widget_id,
                            &target.workflow_id,
                        )
                        .ok()
                })
                .flatten()
                .filter(|chart| chart.config_revision.as_ref() == Some(expected))
                .map(|chart| PresentationDraft {
                    config: chart.config.clone(),
                    display: chart.preferred_display,
                    y_axes: TextEdit::new(chart.config.y_axes.join(", ")),
                    chart,
                    generation: 0,
                    open: None,
                })
        } else {
            None
        };
        let details = self.desktop.read_native_dashboard_editor_details(target);
        let settings = details.as_ref().and_then(|details| {
            matches!(
                target.source,
                Source::SavedSqlReport | Source::QueryChart { .. } | Source::WorkflowTable { .. }
            )
            .then(|| {
                report_settings::Settings::open(
                    self,
                    target,
                    &prepared.title,
                    details,
                    presentation.as_ref(),
                )
            })
        });
        self.native_dashboard_selection.widget_edit = WidgetEdit {
            serial,
            feedback: None,
            creation: None,
            pending: None,
            draft: Some(Draft {
                target: target.clone(),
                lease: prepared.lease_id,
                original_title: prepared.title.clone(),
                title: TextEdit::new(prepared.title),
                ring: tx.by_keys() || tx.focus_visible(),
                invalid: false,
                failure: None,
                details,
                presentation,
                settings,
            }),
        };
        tx.focus(INPUT, tx.by_keys());
    }

    pub(super) fn return_title_focus(&self, draft: &Draft, tx: &mut Tx) {
        tx.return_focus(
            opener(&draft.target.widget_id),
            draft.ring || tx.by_keys() || tx.focus_visible(),
        );
    }

    pub(super) fn cancel_widget_title_edit(&mut self, serial: u64, tx: &mut Tx) {
        let edit = &mut self.native_dashboard_selection.widget_edit;
        if edit.serial != serial {
            return;
        }
        let Some(draft) = edit.draft.take() else {
            return;
        };
        self.desktop
            .release_native_dashboard_widget_title(draft.lease.clone());
        if self.widget_edit_is_current(&draft) {
            self.return_title_focus(&draft, tx);
        }
    }
}
