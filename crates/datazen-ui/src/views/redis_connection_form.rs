use super::{connection_text_field, field_label, AppState, El};
use crate::state_def::ProbeState;
use datazen_ui_api::native_kv::{KvProbeError, KvTopology};
use rune::{
    col, row, text,
    tok::{self},
    TextEdit,
};

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    if state.connection.connection_engine.text.trim() != datazen_ui_api::native_kv::WORKBENCH_ENGINE {
        return col();
    }
    let option = |key: &str, title: String| {
        crate::ui::button::action(key.to_owned(), &title)
            .h(28.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(theme.control_off)
            .child(crate::ui::typography::label(theme, title))
    };
    let input =
        |key: &str, label: &str, field: &TextEdit, edit: fn(&mut AppState) -> &mut TextEdit| {
            col()
                .gap(4.0)
                .child(field_label(label, theme))
                .child(connection_text_field(key, field, edit).build(dark))
        };
    let settings = &state.connection.kv_draft;
    let mut section = col().key("native-redis-connection-options").gap(7.0).child(
        row()
            .gap(8.0)
            .flex_wrap()
            .child(
                option(
                    "native-redis-topology",
                    format!("Topology: {}", settings.topology.label()),
                )
                .on_press(|s: &mut AppState| s.connection.kv_draft.topology = s.connection.kv_draft.topology.next()),
            )
            .child(
                option(
                    "native-redis-tls",
                    format!("TLS: {}", if settings.tls { "on" } else { "off" }),
                )
                .on_press(|s: &mut AppState| s.connection.kv_draft.tls = !s.connection.kv_draft.tls),
            )
            .child(
                option(
                    "native-redis-read-only",
                    format!(
                        "Read only: {}",
                        if settings.read_only { "on" } else { "off" }
                    ),
                )
                .on_press(|s: &mut AppState| s.connection.kv_draft.read_only = !s.connection.kv_draft.read_only),
            ),
    );
    if settings.topology == KvTopology::Sentinel {
        section = section.child(input(
            "native-redis-sentinel-master",
            "Sentinel master name",
            &state.connection.kv_draft.master,
            |s| &mut s.connection.kv_draft.master,
        ));
    }
    if settings.topology != KvTopology::Standalone {
        section = section.child(input(
            "native-redis-nodes",
            "Optional node addresses (host:port, comma-separated)",
            &state.connection.kv_draft.nodes,
            |s| &mut s.connection.kv_draft.nodes,
        ));
    }
    if settings.tls {
        section = section
            .child(input(
                "native-redis-ca",
                "CA certificate (optional PEM path)",
                &state.connection.kv_draft.ca,
                |s| &mut s.connection.kv_draft.ca,
            ))
            .child(input(
                "native-redis-client-cert",
                "Client certificate (optional PEM path)",
                &state.connection.kv_draft.cert,
                |s| &mut s.connection.kv_draft.cert,
            ))
            .child(input(
                "native-redis-client-key",
                "Client private key (optional PEM path)",
                &state.connection.kv_draft.key,
                |s| &mut s.connection.kv_draft.key,
            ));
    }
    let status = match settings.probe {
        ProbeState::Idle => None,
        ProbeState::Pending => Some("Testing Redis…"),
        ProbeState::Finished(Ok(())) => Some("Redis connection succeeded for the tested settings."),
        ProbeState::Finished(Err(error)) => Some(match error {
            KvProbeError::DraftRejected => {
                "Unable to test Redis. Check the address, topology and TLS fields."
            }
            KvProbeError::Unavailable => "The Redis connection test is unavailable.",
            KvProbeError::NotLinked => "Redis is not linked.",
            KvProbeError::TimedOut => "Redis connection test timed out.",
            KvProbeError::Failed => {
                "Redis connection failed. Check the address, credentials and TLS settings."
            }
        }),
    };
    if let Some(status) = status {
        section = section.child(text(status).key("native-redis-probe-status").wrap());
    }
    section
}
