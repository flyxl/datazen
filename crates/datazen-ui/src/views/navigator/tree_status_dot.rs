use rune::{el, Color, El};

use crate::i18n::t;
use crate::ui::kit::kit;
use crate::ui::palette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionStatus {
    #[default]
    Idle,
    Connecting,
    Connected,
    Error,
}

impl ConnectionStatus {
    pub fn from_str(value: Option<&str>) -> Self {
        match value {
            Some("connecting") => Self::Connecting,
            Some("connected") => Self::Connected,
            Some("error") => Self::Error,
            _ => Self::Idle,
        }
    }

    pub fn aria_key(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Connecting => Some("conn.connecting"),
            Self::Connected => Some("conn.connected"),
            Self::Error => Some("conn.failed"),
        }
    }

    pub fn fill(self, dark: bool) -> Option<Color> {
        match self {
            Self::Idle => None,
            Self::Connecting => Some(kit(dark).c.warning.icon),
            Self::Connected => Some(palette::status_ok(dark)),
            Self::Error => Some(palette::status_fail(dark)),
        }
    }

    pub fn pulses(self) -> bool {
        self == Self::Connecting
    }
}

pub fn render_status_dot(
    connection_id: &str,
    active: &[(String, ConnectionStatus)],
    dark: bool,
) -> Option<El> {
    let status = active
        .iter()
        .find(|(id, _)| id == connection_id)
        .map_or(ConnectionStatus::Idle, |(_, status)| *status);
    render_connection_status(connection_id, status, dark)
}

pub(super) fn render_connection_status(
    connection_id: &str,
    status: ConnectionStatus,
    dark: bool,
) -> Option<El> {
    let key = status.aria_key()?;
    let color = status.fill(dark)?;
    let title = t(key);
    Some(
        el().key(format!("tree-status-dot-{connection_id}"))
            .size(8.0, 8.0)
            .radius(4.0)
            .shrink()
            .fill(color)
            .label(title)
            .help(title),
    )
}
