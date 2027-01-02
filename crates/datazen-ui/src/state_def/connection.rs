use datazen_ui_api::native_kv::{KvConnectionOptions, KvProbeError, KvTopology};
use rune::TextEdit;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) enum ProbeState<E> {
    #[default]
    Idle,
    Pending,
    Finished(Result<(), E>),
}

impl<E> ProbeState<E> {
    pub(crate) fn submitted(result: Result<(), E>) -> Self {
        match result {
            Ok(()) => Self::Pending,
            Err(error) => Self::Finished(Err(error)),
        }
    }
}

crate::state_macros::state_with_defaults! {
    pub(crate) struct KvDraft {
        pub topology: KvTopology,
        pub read_only: bool,
        pub tls: bool,
        pub master: TextEdit = TextEdit::new(""),
        pub nodes: TextEdit = TextEdit::new(""),
        pub ca: TextEdit = TextEdit::new(""),
        pub cert: TextEdit = TextEdit::new(""),
        pub key: TextEdit = TextEdit::new(""),
        pub probe: ProbeState<KvProbeError>,
    }
}

impl KvDraft {
    pub(crate) fn options(&self) -> KvConnectionOptions {
        KvConnectionOptions {
            topology: self.topology,
            read_only: self.read_only,
            tls: self.tls,
            sentinel_master: self.master.text.clone(),
            nodes: self.nodes.text.clone(),
            tls_ca: self.ca.text.clone(),
            tls_cert: self.cert.text.clone(),
            tls_key: self.key.text.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppState;
    use datazen_ui_api::AdapterDelivery;

    #[test]
    fn retired_dialog_cannot_replace_the_next_probe_or_its_draft() {
        let mut state = AppState::default();
        state.open_connection_dialog();
        let old = state.connection.connection_dialog_epoch;
        state.connection.kv_draft.probe = ProbeState::Pending;
        state.connection.kv_draft.tls = true;
        state.connection.kv_draft.master = TextEdit::new("first");
        state.close_connection_dialog();
        let done = |epoch| AdapterDelivery::KvProbed {
            epoch,
            result: Ok(()),
        };
        state.deliver_host_job(done(old));
        assert_eq!(state.connection.kv_draft.probe, ProbeState::Idle);
        state.open_connection_dialog();
        assert_eq!(state.connection.kv_draft.options(), KvConnectionOptions::default());
        state.connection.kv_draft.probe = ProbeState::Pending;
        state.deliver_host_job(done(old));
        assert_eq!(state.connection.kv_draft.probe, ProbeState::Pending);
        state.deliver_host_job(done(state.connection.connection_dialog_epoch));
        assert_eq!(state.connection.kv_draft.probe, ProbeState::Finished(Ok(())));
    }
}
