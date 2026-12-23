use datazen_ui_api::{AdapterJob, NativeTunnelProbeError, SavedTunnelKind};
use rune::El;
use rune_kit::Kit;

use super::{is_current, AppState};
use crate::{
    commands::tunnel::SavedTunnelSummary,
    i18n::t,
    views::settings::tunnel_test_dialog::{TunnelTestDialog, TunnelTestDialogState},
};

#[derive(Default)]
pub(super) struct Probe {
    pub(super) dialog: TunnelTestDialogState,
    ticket: String,
}

pub(super) fn open(state: &mut AppState, ticket: &str) {
    let info = &state.native_tunnels;
    if !is_current(state) || !info.loaded || info.modal_open() {
        return;
    }
    let Some(row) = info
        .rows
        .iter()
        .find(|row| row.ticket.as_deref() == Some(ticket))
    else {
        return;
    };
    let Some(epoch) = info.epoch.checked_add(1) else {
        return;
    };
    let summary = SavedTunnelSummary {
        id: row.summary.id.clone(),
        name: row.summary.name.clone(),
        kind: row.summary.kind,
    };
    let info = &mut state.native_tunnels;
    info.epoch = epoch;
    info.probe.ticket = ticket.to_owned();
    info.probe.dialog.open_changed(true, Some(&summary));
}

impl AppState {
    pub(crate) fn finish_native_tunnel_probe(
        &mut self,
        epoch: u64,
        result: Result<u64, NativeTunnelProbeError>,
    ) {
        let info = &self.native_tunnels;
        if !is_current(self)
            || info.epoch != epoch
            || !info.probe.dialog.open
            || !info.probe.dialog.running
        {
            return;
        }
        let language = self.builtin_language();
        let dialog = &mut self.native_tunnels.probe.dialog;
        match result {
            Ok(ms) => dialog.note_success(ms),
            Err(error) => {
                use NativeTunnelProbeError::*;
                let proxy = dialog
                    .tunnel
                    .as_ref()
                    .is_some_and(|t| t.kind == SavedTunnelKind::HttpProxy);
                let relay = dialog
                    .tunnel
                    .as_ref()
                    .is_some_and(|t| t.kind == SavedTunnelKind::WebSocket);
                let key = match error {
                    Credential if relay => "settings.nativeTunnels.relayProbeCredential",
                    Timeout if relay => "settings.nativeTunnels.relayProbeTimeout",
                    Connection if relay => "settings.nativeTunnels.relayProbeConnection",
                    Credential if proxy => "settings.nativeTunnels.proxyProbeCredential",
                    Timeout if proxy => "settings.nativeTunnels.proxyProbeTimeout",
                    Connection if proxy => "settings.nativeTunnels.proxyProbeConnection",
                    Unavailable => "common.operationFailed",
                    Changed => "settings.nativeTunnels.probeChanged",
                    InvalidTarget => "settings.tunnels.test.hostRequired",
                    Credential => "settings.nativeTunnels.probeCredential",
                    TrustStore => "settings.nativeTunnels.probeTrustStore",
                    Timeout => "settings.nativeTunnels.probeTimeout",
                    Connection => "settings.nativeTunnels.probeConnection",
                };
                let message = crate::i18n::with_language(language, || t(key)).to_owned();
                dialog.note_failure(&message);
            }
        }
    }
}

pub(super) fn dialog(state: &AppState, dark: bool, kit: &Kit, layer: &mut Vec<El>) {
    TunnelTestDialog::new(
        &state.native_tunnels.probe.dialog,
        dark,
        |s: &mut AppState| &mut s.native_tunnels.probe.dialog,
    )
    .on_close(|s| s.native_tunnels.probe = Probe::default())
    .on_run(|s, _, host, port| {
        let epoch = s.native_tunnels.epoch;
        let started = s.desktop.begin_job(AdapterJob::ProbeNativeTunnel {
            epoch,
            ticket: s.native_tunnels.probe.ticket.clone(),
            host: host.to_owned(),
            port,
        });
        if !started {
            s.finish_native_tunnel_probe(epoch, Err(NativeTunnelProbeError::Unavailable));
        }
    })
    .build(kit, layer);
}
