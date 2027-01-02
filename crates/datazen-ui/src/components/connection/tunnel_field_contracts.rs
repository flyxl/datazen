
use std::rc::Rc;

use rune::TextEdit;

pub use datazen_ui_api::{HttpProxyScheme, SshAuthMethod, WebSocketMode as WsMode};

pub trait TunnelFieldChoice<const N: usize>: Copy + Default {
    const ALL: [Self; N];

    fn value(self) -> &'static str;
    fn label(self) -> &'static str;

    fn from_value(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.value() == value)
            .unwrap_or_default()
    }
}

impl TunnelFieldChoice<3> for SshAuthMethod {
    const ALL: [Self; 3] = [Self::Password, Self::PrivateKey, Self::Agent];

    fn value(self) -> &'static str {
        self.as_str()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Password => "newConn.authPassword",
            Self::PrivateKey => "newConn.authKey",
            Self::Agent => "newConn.authAgent",
        }
    }
}

impl TunnelFieldChoice<2> for HttpProxyScheme {
    const ALL: [Self; 2] = [Self::Http, Self::Https];

    fn value(self) -> &'static str {
        self.as_str()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Https => "HTTPS",
        }
    }
}

impl TunnelFieldChoice<2> for WsMode {
    const ALL: [Self; 2] = [Self::DatazenV1, Self::RawBinary];

    fn value(self) -> &'static str {
        self.as_str()
    }

    fn label(self) -> &'static str {
        match self {
            Self::DatazenV1 => "newConn.wsModeDatazen",
            Self::RawBinary => "newConn.wsModeRaw",
        }
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct SshTunnelFieldsValue {
        pub enabled: bool,
        pub host: TextEdit = TextEdit::new(""),
        pub port: TextEdit = TextEdit::new("22"),
        pub username: TextEdit = TextEdit::new(""),
        pub auth_method: SshAuthMethod,
        pub password: TextEdit = TextEdit::new(""),
        pub key_path: TextEdit = TextEdit::new(""),
        pub passphrase: TextEdit = TextEdit::new(""),
        pub jump_enabled: bool,
        pub jump_host: TextEdit = TextEdit::new(""),
        pub jump_port: TextEdit = TextEdit::new("22"),
        pub jump_username: TextEdit = TextEdit::new(""),
        pub jump_auth_method: SshAuthMethod,
        pub jump_password: TextEdit = TextEdit::new(""),
        pub jump_key_path: TextEdit = TextEdit::new(""),
        pub jump_passphrase: TextEdit = TextEdit::new(""),
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct HttpProxyTunnelFieldsValue {
        pub host: TextEdit = TextEdit::new(""),
        pub port: TextEdit = TextEdit::new("8080"),
        pub scheme: HttpProxyScheme,
        pub scheme_open: bool,
        pub username: TextEdit = TextEdit::new(""),
        pub password: TextEdit = TextEdit::new(""),
        pub timeout: TextEdit = TextEdit::new("30"),
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct WebSocketTunnelFieldsValue {
        pub url: TextEdit = TextEdit::new(""),
        pub mode: WsMode,
        pub mode_open: bool,
        pub timeout: TextEdit = TextEdit::new("30"),
        pub auth_token: TextEdit = TextEdit::new(""),
    }
}

pub type TabFill = Rc<dyn Fn() + 'static>;

pub fn noop_tab_fill() -> TabFill {
    Rc::new(|| {})
}

pub const FORM_TRACK_FIELDS: [&str; 12] = [
    "supports_ssh",
    "enabled",
    "set_enabled",
    "jump_enabled",
    "set_jump_enabled",
    "jump_host",
    "jump_port",
    "jump_username",
    "jump_auth_method",
    "jump_password",
    "jump_key_path",
    "jump_passphrase",
];


pub fn is_positive_port(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    match trimmed.parse::<f64>() {
        Ok(port) => port.is_finite() && port > 0.0,
        Err(_) => false,
    }
}

pub fn is_ws_url_valid(url: &str) -> bool {
    !url.trim().is_empty()
}

pub fn ssh_inline_valid(enabled: bool, host: &str, username: &str) -> bool {
    enabled && !host.trim().is_empty() && !username.trim().is_empty()
}

pub fn http_proxy_inline_valid(host: &str, port: &str) -> bool {
    !host.trim().is_empty() && is_positive_port(port)
}

pub fn websocket_inline_valid(url: &str) -> bool {
    is_ws_url_valid(url)
}
