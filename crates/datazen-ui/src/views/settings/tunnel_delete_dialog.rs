//! Tunnel usage and unbind/delete outcomes. The mounted dialog lives in tunnels_delete.

use crate::commands::tunnel::TunnelUsage;
use crate::i18n::t;
use crate::views::settings::tunnel_deletion::DeleteTunnelOutcome;

/// `DialogError` — a raw IPC message or a translation key resolved
/// at render time (the effect must not depend on the `t` function's
/// identity — the React file's own note).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogError {
    Message(String),
    Key(&'static str),
}

impl DialogError {
    /// `toDialogError(e, fallbackKey)`: the transport's own words
    /// when it has any, the fallback key otherwise.
    pub fn classify(error: &str, fallback_key: &'static str) -> Self {
        if !error.is_empty() {
            Self::Message(error.to_owned())
        } else {
            Self::Key(fallback_key)
        }
    }

    /// The rendered text (`'key' in error ? t(error.key) :
    /// error.message`).
    pub fn text(&self) -> &str {
        match self {
            Self::Message(message) => message,
            Self::Key(key) => t(key),
        }
    }
}

/// The dialog's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TunnelDeleteDialogState {
    pub open: bool,
    /// The tunnel under deletion (`None` = closed / none).
    pub tunnel: Option<crate::commands::tunnel::SavedTunnelSummary>,
    /// The usage read's answer.
    pub usage: Option<TunnelUsage>,
    /// The usage read in flight.
    pub loading: bool,
    /// The confirm in flight (disables everything but rendering).
    pub busy: bool,
    pub error: Option<DialogError>,
    /// The rollback note (`{restored}` / `{failed}`).
    pub note: Option<String>,
}

impl TunnelDeleteDialogState {
    /// The `useEffect([open, tunnelId])` arm: an open with an id
    /// resets the run and arms the usage read; closing (or an idless
    /// open) leaves nothing to read. Answers whether the host
    /// should run `getTunnelUsage`.
    pub fn open_changed(
        &mut self,
        open: bool,
        tunnel: Option<&crate::commands::tunnel::SavedTunnelSummary>,
    ) -> bool {
        self.open = open;
        self.tunnel = tunnel.cloned();
        if !open || tunnel.is_none() {
            return false;
        }
        self.usage = None;
        self.error = None;
        self.note = None;
        self.busy = false;
        self.loading = true;
        true
    }

    /// The tunnel id under deletion.
    pub fn tunnel_id(&self) -> Option<&str> {
        self.tunnel.as_ref().map(|t| t.id.as_str())
    }

    /// The usage read's answer (the `cancelled` guard: a closed or
    /// retargeted dialog's late answer never lands; the `finally`
    /// clears the loading either way for the live one).
    pub fn note_usage(&mut self, usage: TunnelUsage) -> bool {
        if !self.open || self.tunnel.is_none() {
            return false;
        }
        self.usage = Some(usage);
        self.loading = false;
        true
    }

    /// The usage read's failure.
    pub fn note_usage_error(&mut self, error: &str) -> bool {
        if !self.open || self.tunnel.is_none() {
            return false;
        }
        self.error = Some(DialogError::classify(
            error,
            "settings.tunnels.delete.failed",
        ));
        self.loading = false;
        true
    }

    /// `handleConfirm`'s gate: `if (!tunnelId || busy) return`.
    pub fn confirm_gate(&self) -> bool {
        self.tunnel.is_some() && !self.busy
    }

    /// The confirm's head: busy arms, the previous error and note
    /// clear.
    pub fn begin_confirm(&mut self) {
        self.busy = true;
        self.error = None;
        self.note = None;
    }

    /// The confirm's answer: a `deleted` outcome closes (the host's
    /// `onClose` — the audit pins it); an `unbind-failed` one raises
    /// the unbind error and the rollback note when references got
    /// stuck; a `delete-failed` one raises the delete error. The
    /// `finally` clears busy in every arm that stays open.
    pub fn note_confirm_outcome(&mut self, outcome: &DeleteTunnelOutcome) -> bool {
        match outcome {
            DeleteTunnelOutcome::Deleted { .. } => {
                // `onClose(); return;` — the finally still clears busy
                // (unobservable while closed, but React's arm does).
                self.busy = false;
                self.open = false;
                true
            }
            DeleteTunnelOutcome::UnbindFailed {
                message,
                rolled_back,
                rollback_failed,
            } => {
                self.error = Some(DialogError::Message(format!(
                    "{} {}",
                    t("settings.tunnels.delete.unbindFailed"),
                    message
                )));
                if !rollback_failed.is_empty() {
                    self.note = Some(
                        t("settings.tunnels.delete.rollbackNote")
                            .replace("{restored}", &rolled_back.len().to_string())
                            .replace("{failed}", &rollback_failed.join(", ")),
                    );
                }
                self.busy = false;
                true
            }
            DeleteTunnelOutcome::DeleteFailed { message, .. } => {
                self.error = Some(DialogError::Message(format!(
                    "{} {}",
                    t("settings.tunnels.delete.deleteFailed"),
                    message
                )));
                self.busy = false;
                true
            }
        }
    }

    /// The confirm's throw arm (`catch (e)`).
    pub fn note_confirm_error(&mut self, error: &str) {
        self.error = Some(DialogError::classify(
            error,
            "settings.tunnels.delete.failed",
        ));
        self.busy = false;
    }

    /// The affected connection names (`usage?.connectionNames ?? []`).
    pub fn affected_names(&self) -> &[String] {
        self.usage
            .as_ref()
            .map(|u| u.connection_names.as_slice())
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> crate::commands::tunnel::SavedTunnelSummary {
        crate::commands::tunnel::SavedTunnelSummary {
            id: "t-1".to_owned(),
            name: "Prod Bastion".to_owned(),
            kind: datazen_ui_api::SavedTunnelKind::Ssh,
        }
    }

    fn usage(names: &[&str]) -> TunnelUsage {
        TunnelUsage {
            connection_ids: names.iter().map(|n| format!("c-{}", n)).collect(),
            connection_names: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    #[test]
    fn the_open_arms_the_usage_read_and_resets_the_run() {
        let mut state = TunnelDeleteDialogState::default();
        // A closed dialog reads nothing.
        assert!(!state.open_changed(false, None));
        assert!(
            !state.open_changed(true, None),
            "an idless open reads nothing"
        );
        // An open with an id arms the read.
        assert!(state.open_changed(true, Some(&summary())));
        assert!(state.loading);
        assert!(state.usage.is_none());
        assert!(state.error.is_none());
        assert!(!state.busy);
        // The read lands.
        assert!(state.note_usage(usage(&["Alpha", "Beta"])));
        assert!(!state.loading);
        assert_eq!(state.affected_names(), ["Alpha", "Beta"]);
        // A re-open resets a previous run's leftovers.
        state.error = Some(DialogError::Message("stale".to_owned()));
        state.note = Some("stale note".to_owned());
        state.busy = true;
        assert!(state.open_changed(true, Some(&summary())));
        assert!(state.loading, "the read re-arms");
        assert!(state.error.is_none(), "the stale error clears");
        assert!(state.note.is_none());
        assert!(!state.busy);
    }

    #[test]
    fn a_closed_dialogs_late_answer_never_lands() {
        let mut state = TunnelDeleteDialogState::default();
        state.open_changed(true, Some(&summary()));
        state.open = false; // the close between the read and the answer
        assert!(!state.note_usage(usage(&["Alpha"])));
        assert!(state.usage.is_none());
        assert!(!state.note_usage_error("boom"));
        assert!(state.error.is_none());
    }

    #[test]
    fn the_usage_error_falls_back_to_the_key() {
        let mut state = TunnelDeleteDialogState::default();
        state.open_changed(true, Some(&summary()));
        assert!(state.note_usage_error(""));
        assert_eq!(
            state.error,
            Some(DialogError::Key("settings.tunnels.delete.failed")),
            "an empty message uses the fallback key"
        );
        state.note_usage_error("ipc exploded");
        assert_eq!(
            state.error,
            Some(DialogError::Message("ipc exploded".to_owned()))
        );
        assert_eq!(
            DialogError::Key("settings.tunnels.delete.failed").text(),
            t("settings.tunnels.delete.failed")
        );
    }

    #[test]
    fn the_confirm_flows_settle_their_outcomes() {
        let mut state = TunnelDeleteDialogState::default();
        state.open_changed(true, Some(&summary()));
        state.note_usage(usage(&["Alpha"]));

        // The gate.
        assert!(state.confirm_gate());
        // A deleted outcome closes the dialog.
        state.begin_confirm();
        assert!(state.busy);
        assert!(state.note_confirm_outcome(&DeleteTunnelOutcome::Deleted {
            unbound_connection_ids: vec!["c-Alpha".to_owned()]
        }));
        assert!(!state.open, "onClose fired");
        assert!(!state.busy, "busy never shows again");

        // An unbind failure raises the error; the note only when
        // references got stuck.
        state.open_changed(true, Some(&summary()));
        state.note_usage(usage(&["Alpha"]));
        state.begin_confirm();
        assert!(
            state.note_confirm_outcome(&DeleteTunnelOutcome::UnbindFailed {
                message: "cannot save c1".to_owned(),
                rolled_back: vec!["c2".to_owned(), "c1".to_owned()],
                rollback_failed: Vec::new(),
            })
        );
        assert!(!state.busy, "the finally cleared");
        assert!(state.open, "the dialog stays for the error");
        assert_eq!(
            state.error,
            Some(DialogError::Message(format!(
                "{} cannot save c1",
                t("settings.tunnels.delete.unbindFailed")
            )))
        );
        assert!(state.note.is_none(), "no stuck references, no note");

        // With stuck references the note rides.
        state.begin_confirm();
        assert!(
            state.note_confirm_outcome(&DeleteTunnelOutcome::UnbindFailed {
                message: "no".to_owned(),
                rolled_back: vec!["c1".to_owned()],
                rollback_failed: vec!["c2".to_owned(), "c3".to_owned()],
            })
        );
        let note = state.note.as_ref().unwrap();
        let expected = t("settings.tunnels.delete.rollbackNote")
            .replace("{restored}", "1")
            .replace("{failed}", "c2, c3");
        assert_eq!(note, &expected);

        // A delete failure raises its own error and stays open.
        state.open_changed(true, Some(&summary()));
        state.begin_confirm();
        assert!(
            state.note_confirm_outcome(&DeleteTunnelOutcome::DeleteFailed {
                message: "cannot delete".to_owned(),
                unbound_connection_ids: Vec::new(),
            })
        );
        assert!(!state.busy);
        assert!(state.open);
        assert_eq!(
            state.error,
            Some(DialogError::Message(format!(
                "{} cannot delete",
                t("settings.tunnels.delete.deleteFailed")
            )))
        );

        // The throw arm.
        state.begin_confirm();
        state.note_confirm_error("");
        assert_eq!(
            state.error,
            Some(DialogError::Key("settings.tunnels.delete.failed"))
        );
        assert!(!state.busy);
    }

    #[test]
    fn the_gate_refuses_a_busy_or_idless_dialog() {
        let mut state = TunnelDeleteDialogState::default();
        assert!(!state.confirm_gate(), "no tunnel");
        state.open_changed(true, Some(&summary()));
        assert!(state.confirm_gate());
        state.begin_confirm();
        assert!(!state.confirm_gate(), "busy refuses a second confirm");
    }
}
