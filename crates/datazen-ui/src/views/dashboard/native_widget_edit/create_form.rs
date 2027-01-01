//! Layout of the manual/captured report creation form. The parent owns the
//! draft lease, exact board admission, save/cancel actions and feedback.
use super::super::native_overlay;
use super::{controls, valid_title, widget_input, CreateDraft, CREATE_INPUT};
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{field::TextField, prelude::*},
};

const CREATE_SAVE: &str = "dashboard-report-create-save";
const CREATE_CANCEL: &str = "dashboard-report-create-cancel";

pub(super) fn create_overlay(
    state: &AppState,
    board: &str,
    draft: &CreateDraft,
    dark: bool,
    k: &Kit,
) -> Option<El> {
    if board != draft.board {
        return None;
    }
    let serial = state.native_dashboard_selection.widget_edit.serial;
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.finish_manual_report(serial, false, tx);
    let save = move |s: &mut AppState, tx: &mut Tx| s.finish_manual_report(serial, true, tx);
    let can_save = draft.selected.is_some()
        && draft.title.preedit().is_none()
        && valid_title(&draft.title.text);
    let field = TextField::standard(CREATE_INPUT, &draft.title)
        .label(t("dashboard.nativeWidgetTitleField"))
        .on_edit(widget_input(serial, |edit| {
            Some(&mut edit.creation.as_mut()?.title)
        }))
        .build(dark)
        .w_full();
    let list = col()
        .w_full()
        .flex_height()
        .scroll(rune::ScrollSpec::default())
        .gap(4.0)
        .children(draft.choices.iter().map(|choice| {
            let chosen = draft.selected.as_ref() == Some(&choice.id);
            let id = choice.id.clone();
            let key = format!("dashboard-report-source-{id}");
            let activate = move |s: &mut AppState, _: &mut Tx| {
                let e = &mut s.native_dashboard_selection.widget_edit;
                if e.serial == serial {
                    if let Some(d) = e.creation.as_mut() {
                        d.selected = Some(id.clone());
                    }
                }
            };
            let label = format!("{} ({})", choice.name, choice.id);
            let button = button::regular(
                label,
                if chosen {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                },
            );
            button::activated(button, k, key, activate)
        }));
    let (cancel_button, save_button) =
        controls::actions(k, can_save, CREATE_SAVE, save, CREATE_CANCEL, cancel);
    let label = t(if draft.captured {
        "dashboard.nativeCapturedReportAdd"
    } else {
        "dashboard.nativeReportAdd"
    });
    let description = t(if draft.captured {
        "dashboard.nativeCapturedReportDescription"
    } else {
        "dashboard.nativeReportManualWorkflow"
    });
    let pane = controls::panel(k, "dashboard-report-create-panel", label, 448.0, cancel)
        .padding(16.0)
        .gap(12.0)
        .child(text(label).font(k.ty.body).color(k.c.text_base))
        .child(text(description).wrap().color(k.c.text_muted))
        .child(field)
        .child(list)
        .child(controls::action_row(cancel_button, save_button));
    Some(native_overlay::side_panel(k, pane))
}
