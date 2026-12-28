//! Draft validation and save transitions. The native editors live under tunnels_live.

use datazen_ui_api::SavedTunnelKind;

use crate::i18n::t;
use crate::views::settings::tunnel_delete_dialog::DialogError;
use crate::views::settings::tunnel_draft::{
    empty_tunnel_draft, tunnel_draft_problem, TunnelDraft, TunnelDraftProblem,
};

/// The dialog's state.
#[derive(Clone, Debug, PartialEq)]
pub struct TunnelEditDialogState {
    pub open: bool,
    /// The entity being edited (`None` = a blank create form).
    pub tunnel_id: Option<String>,
    /// The draft (the string-field model the carried module owns).
    pub draft: TunnelDraft,
    /// The entity read in flight.
    pub loading: bool,
    /// The save in flight.
    pub saving: bool,
    /// Any edit landed since the open.
    pub dirty: bool,
    pub error: Option<DialogError>,
}

impl Default for TunnelEditDialogState {
    fn default() -> Self {
        Self {
            open: false,
            tunnel_id: None,
            draft: empty_tunnel_draft(),
            loading: false,
            saving: false,
            dirty: false,
            error: None,
        }
    }
}

impl TunnelEditDialogState {
    /// The `useEffect([open, tunnelId])` arm: opening always starts
    /// from a clean form — blank when creating (no read), the
    /// stored entity when editing (the host fetches `getTunnel`).
    /// Answers whether the read should run.
    pub fn open_changed(&mut self, open: bool, tunnel_id: Option<&str>) -> bool {
        self.open = open;
        self.tunnel_id = tunnel_id.map(str::to_owned);
        self.error = None;
        self.saving = false;
        self.dirty = false;
        if !open {
            self.loading = false;
            return false;
        }
        let Some(_id) = tunnel_id else {
            // `setDraft(emptyTunnelDraft())` — the create branch's
            // clean form.
            self.draft = empty_tunnel_draft();
            self.loading = false;
            return false;
        };
        // The edit branch keeps the previous form until the fetch
        // answers (React's setDraft happens in the then/catch; the
        // loading line is the only face meanwhile).
        self.loading = true;
        true
    }

    /// The entity read's answer (the `cancelled` guard: a closed or
    /// retargeted dialog's late answer never lands; the `finally`
    /// clears the loading either way for the live one).
    pub fn note_entity(&mut self, draft: TunnelDraft) -> bool {
        if !self.open || self.tunnel_id.is_none() {
            return false;
        }
        self.draft = draft;
        self.loading = false;
        true
    }

    /// The read answered `null` (the entity is gone).
    pub fn note_entity_missing(&mut self) -> bool {
        if !self.open || self.tunnel_id.is_none() {
            return false;
        }
        self.error = Some(DialogError::Key("settings.tunnels.editor.loadFailed"));
        self.draft = empty_tunnel_draft();
        self.loading = false;
        true
    }

    /// The read's failure.
    pub fn note_entity_error(&mut self, error: &str) -> bool {
        if !self.open || self.tunnel_id.is_none() {
            return false;
        }
        self.error = Some(DialogError::classify(
            error,
            "settings.tunnels.editor.loadFailed",
        ));
        self.loading = false;
        true
    }

    /// `setDraft((d) => ({ ...d, name }))` + dirty.
    pub fn set_name(&mut self, name: String) {
        self.dirty = true;
        self.draft.name = name;
    }

    /// `setDraft((d) => ({ ...d, kind }))` + dirty.
    pub fn set_kind(&mut self, kind: SavedTunnelKind) {
        self.dirty = true;
        self.draft.kind = kind;
    }

    /// `patchSsh` (a field-level patch + dirty).
    pub fn patch_ssh(&mut self, patch: TunnelSshPatch) {
        self.dirty = true;
        match patch {
            TunnelSshPatch::Host(v) => self.draft.ssh.host = v,
            TunnelSshPatch::Port(v) => self.draft.ssh.port = v,
            TunnelSshPatch::Username(v) => self.draft.ssh.username = v,
            TunnelSshPatch::Password(v) => self.draft.ssh.password = v,
            TunnelSshPatch::KeyPath(v) => self.draft.ssh.key_path = v,
            TunnelSshPatch::Passphrase(v) => self.draft.ssh.passphrase = v,
        }
    }

    /// `patchJump`.
    pub fn patch_jump(&mut self, patch: TunnelJumpPatch) {
        self.dirty = true;
        match patch {
            TunnelJumpPatch::Enabled(v) => self.draft.ssh.jump.enabled = v,
            TunnelJumpPatch::Host(v) => self.draft.ssh.jump.host = v,
            TunnelJumpPatch::Port(v) => self.draft.ssh.jump.port = v,
            TunnelJumpPatch::Username(v) => self.draft.ssh.jump.username = v,
            TunnelJumpPatch::Password(v) => self.draft.ssh.jump.password = v,
            TunnelJumpPatch::KeyPath(v) => self.draft.ssh.jump.key_path = v,
            TunnelJumpPatch::Passphrase(v) => self.draft.ssh.jump.passphrase = v,
        }
    }

    /// `patchHttpProxy`.
    pub fn patch_http_proxy(&mut self, patch: TunnelHttpProxyPatch) {
        self.dirty = true;
        match patch {
            TunnelHttpProxyPatch::Host(v) => self.draft.http_proxy.host = v,
            TunnelHttpProxyPatch::Port(v) => self.draft.http_proxy.port = v,
            TunnelHttpProxyPatch::Username(v) => self.draft.http_proxy.username = v,
            TunnelHttpProxyPatch::Password(v) => self.draft.http_proxy.password = v,
            TunnelHttpProxyPatch::Timeout(v) => self.draft.http_proxy.timeout = v,
        }
    }

    /// `patchWebSocket`.
    pub fn patch_web_socket(&mut self, patch: TunnelWebSocketPatch) {
        self.dirty = true;
        match patch {
            TunnelWebSocketPatch::Url(v) => self.draft.websocket.url = v,
            TunnelWebSocketPatch::AuthToken(v) => self.draft.websocket.auth_token = v,
            TunnelWebSocketPatch::Timeout(v) => self.draft.websocket.timeout = v,
        }
    }

    /// `problem` — the draft's first unmet requirement.
    pub fn problem(&self) -> Option<TunnelDraftProblem> {
        tunnel_draft_problem(&self.draft)
    }

    /// `pending` — `loading || saving`.
    pub fn pending(&self) -> bool {
        self.loading || self.saving
    }

    /// `hint` — the problem's message, only once dirty.
    pub fn hint(&self) -> Option<&'static str> {
        if !self.dirty {
            return None;
        }
        self.problem().map(|problem| t(problem.message_key()))
    }

    /// `handleSave`'s gate: `if (problem || pending) return`.
    pub fn save_gate(&self) -> bool {
        self.problem().is_none() && !self.pending()
    }

    /// The save's head: `setSaving(true); setError(null);` — the
    /// entity build happens in the host (it owns `newTunnelId`).
    pub fn begin_save(&mut self) {
        self.saving = true;
        self.error = None;
    }

    /// The save's answer: `onSaved(); onClose();` (the host fires
    /// both slots; busy clears in the finally either way).
    pub fn note_save_ok(&mut self) {
        self.saving = false;
        self.open = false;
    }

    /// The save's failure.
    pub fn note_save_error(&mut self, error: &str) {
        self.error = Some(DialogError::classify(
            error,
            "settings.tunnels.editor.saveFailed",
        ));
        self.saving = false;
    }
}

/// `patchSsh`'s payload (the field-level patch).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelSshPatch {
    Host(String),
    Port(String),
    Username(String),
    Password(String),
    KeyPath(String),
    Passphrase(String),
}

/// `patchJump`'s payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelJumpPatch {
    Enabled(bool),
    Host(String),
    Port(String),
    Username(String),
    Password(String),
    KeyPath(String),
    Passphrase(String),
}

/// `patchHttpProxy`'s payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelHttpProxyPatch {
    Host(String),
    Port(String),
    Username(String),
    Password(String),
    Timeout(String),
}

/// `patchWebSocket`'s payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelWebSocketPatch {
    Url(String),
    AuthToken(String),
    Timeout(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::settings::tunnel_draft::{draft_to_saved_tunnel, saved_tunnel_to_draft};
    use datazen_ui_api::SavedTunnelKind;

    fn valid_draft() -> TunnelDraft {
        let mut draft = empty_tunnel_draft();
        draft.name = "Bastion".to_owned();
        draft.ssh.host = "bastion.example.com".to_owned();
        draft.ssh.username = "ops".to_owned();
        draft
    }

    #[test]
    fn the_open_resets_to_a_blank_create_or_arms_the_read() {
        let mut state = TunnelEditDialogState::default();
        // A blank create: no read.
        assert!(!state.open_changed(true, None));
        assert!(state.open);
        assert_eq!(state.draft.id, None);
        assert!(!state.loading);
        assert_eq!(state.draft.name, "", "blank form");
        // An edit: the read arms — and the previous form stays until
        // the fetch answers (React's setDraft is in the then/catch;
        // the loading line is the only face meanwhile).
        state.set_name("Stale Form".to_owned());
        state.patch_ssh(TunnelSshPatch::Host("stale-host".to_owned()));
        assert!(state.open_changed(true, Some("t-1")));
        assert!(state.loading);
        assert_eq!(
            state.draft.name, "Stale Form",
            "the previous form stays while loading"
        );
        assert_eq!(state.draft.ssh.host, "stale-host");
        // The entity lands and replaces it.
        let mut entity_draft = valid_draft();
        entity_draft.id = Some("t-1".to_owned());
        assert!(state.note_entity(entity_draft.clone()));
        assert!(!state.loading);
        assert_eq!(state.draft.id, Some("t-1".to_owned()));
        assert_eq!(state.draft.ssh.host, "bastion.example.com");
        // A re-open resets the leftovers.
        state.dirty = true;
        state.error = Some(DialogError::Message("stale".to_owned()));
        assert!(state.open_changed(true, Some("t-1")));
        assert!(state.loading);
        assert!(!state.dirty, "dirty resets");
        assert!(state.error.is_none(), "the error clears");
        // Closing leaves nothing to read.
        assert!(!state.open_changed(false, Some("t-1")));
        // Re-open, land the entity, then switch to a create: the
        // blank form lands (the stale entity never bleeds into the
        // create).
        assert!(state.open_changed(true, Some("t-1")));
        assert!(state.note_entity(entity_draft));
        assert_eq!(state.draft.ssh.host, "bastion.example.com");
        assert!(!state.open_changed(true, None));
        assert_eq!(state.draft.name, "", "the create branch is blank");
        assert_eq!(state.draft.ssh.host, "", "the loaded entity clears");
        assert_eq!(state.draft.id, None);
    }

    #[test]
    fn the_missing_entity_and_failed_read_raise_their_errors() {
        let mut state = TunnelEditDialogState::default();
        state.open_changed(true, Some("t-1"));
        // An entity lands first, then a re-open's read answers
        // missing: the blank draft must replace the loaded one.
        let mut entity_draft = valid_draft();
        entity_draft.id = Some("t-1".to_owned());
        assert!(state.note_entity(entity_draft));
        assert_eq!(state.draft.ssh.host, "bastion.example.com");
        state.open_changed(true, Some("t-1"));
        assert!(state.note_entity_missing());
        assert_eq!(
            state.error,
            Some(DialogError::Key("settings.tunnels.editor.loadFailed"))
        );
        assert_eq!(state.draft.name, "", "the blank draft lands");
        assert_eq!(state.draft.ssh.host, "", "the loaded entity clears too");
        assert!(!state.loading);

        state.open_changed(true, Some("t-1"));
        assert!(state.note_entity_error("ipc exploded"));
        assert_eq!(
            state.error,
            Some(DialogError::Message("ipc exploded".to_owned()))
        );
        assert!(!state.loading);
        // The fallback key for an empty message.
        state.open_changed(true, Some("t-1"));
        assert!(state.note_entity_error(""));
        assert_eq!(
            state.error,
            Some(DialogError::Key("settings.tunnels.editor.loadFailed"))
        );
        // A closed dialog's late answer never lands.
        state.open = false;
        assert!(!state.note_entity_missing());
    }

    #[test]
    fn every_edit_latches_dirty() {
        let mut state = TunnelEditDialogState::default();
        state.open_changed(true, None);
        assert!(!state.dirty);
        state.set_name("Bastion".to_owned());
        assert!(state.dirty);
        state.set_kind(SavedTunnelKind::HttpProxy);
        state.patch_ssh(TunnelSshPatch::Host("h".to_owned()));
        state.patch_jump(TunnelJumpPatch::Enabled(true));
        state.patch_http_proxy(TunnelHttpProxyPatch::Host("p".to_owned()));
        state.patch_web_socket(TunnelWebSocketPatch::Url("wss://x".to_owned()));
        assert_eq!(state.draft.name, "Bastion");
        assert_eq!(state.draft.kind, SavedTunnelKind::HttpProxy);
        assert_eq!(state.draft.ssh.host, "h");
        assert!(state.draft.ssh.jump.enabled);
        assert_eq!(state.draft.http_proxy.host, "p");
        assert_eq!(state.draft.websocket.url, "wss://x");
    }

    #[test]
    fn the_hint_and_gate_follow_the_problem() {
        let mut state = TunnelEditDialogState::default();
        state.open_changed(true, None);
        // The empty draft's problem is the name, but the hint stays
        // hidden until dirty.
        assert_eq!(state.problem(), Some(TunnelDraftProblem::Name));
        assert_eq!(state.hint(), None, "not dirty yet");
        assert!(!state.save_gate(), "a problem blocks the save");
        state.set_name("  ".to_owned()); // whitespace-only stays a problem
        assert_eq!(state.hint(), Some(t("settings.tunnels.validation.name")));
        state.set_name("Bastion".to_owned());
        // The blank draft's ssh block still misses its host and
        // username — the problem moves there once the name lands.
        assert_eq!(state.problem(), Some(TunnelDraftProblem::SshHost));
        assert_eq!(state.hint(), Some(t("settings.tunnels.validation.sshHost")));
        state.patch_ssh(TunnelSshPatch::Host("bastion.example.com".to_owned()));
        state.patch_ssh(TunnelSshPatch::Username("ops".to_owned()));
        assert_eq!(state.problem(), None);
        assert_eq!(state.hint(), None, "no problem, no hint");
        assert!(state.save_gate());
        // The loading arm blocks too.
        state.open_changed(true, Some("t-1"));
        assert!(state.loading);
        assert!(!state.save_gate(), "pending blocks the save");
    }

    #[test]
    fn the_save_flows_settle() {
        let mut state = TunnelEditDialogState::default();
        state.open_changed(true, None);
        state.set_name("Bastion".to_owned());
        state.patch_ssh(TunnelSshPatch::Host("bastion.example.com".to_owned()));
        state.patch_ssh(TunnelSshPatch::Username("ops".to_owned()));

        // A success fires onSaved then onClose (the note is the
        // close; the host's onSaved slot is its own — the audit pins
        // the order through the button's wiring).
        state.begin_save();
        assert!(state.saving);
        assert!(state.pending());
        state.note_save_ok();
        assert!(!state.open, "onClose fired");
        assert!(!state.saving);

        // A failure stays open with the error.
        state.open_changed(true, None);
        state.set_name("Bastion".to_owned());
        state.patch_ssh(TunnelSshPatch::Host("bastion.example.com".to_owned()));
        state.patch_ssh(TunnelSshPatch::Username("ops".to_owned()));
        state.begin_save();
        state.note_save_error("write refused");
        assert!(state.open);
        assert_eq!(
            state.error,
            Some(DialogError::Message("write refused".to_owned()))
        );
        assert!(!state.saving);
        state.begin_save();
        state.note_save_error("");
        assert_eq!(
            state.error,
            Some(DialogError::Key("settings.tunnels.editor.saveFailed"))
        );
    }

    #[test]
    fn the_entity_build_rides_the_carried_module() {
        // The dialog's save path builds through the carried module:
        // an edit keeps its id, a create takes the host's mint.
        let mut state = TunnelEditDialogState::default();
        state.open_changed(true, None);
        state.set_name("Bastion".to_owned());
        state.patch_ssh(TunnelSshPatch::Host("bastion.example.com".to_owned()));
        state.patch_ssh(TunnelSshPatch::Username("ops".to_owned()));
        let created = draft_to_saved_tunnel(&state.draft, "minted-1");
        assert_eq!(created.id, "minted-1");
        assert_eq!(created.kind, SavedTunnelKind::Ssh);

        // The edit path round-trips.
        let back = saved_tunnel_to_draft(&created);
        let updated = draft_to_saved_tunnel(&back, "minted-1");
        assert_eq!(updated.id, "minted-1");
        assert_eq!(updated.ssh.as_ref().unwrap().host, "bastion.example.com");
    }
}
