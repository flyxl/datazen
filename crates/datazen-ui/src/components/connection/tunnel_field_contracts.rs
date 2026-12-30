//! Port of `packages/frontend/src/components/connection/tunnelFieldContracts.ts`
//! plus the pure tunnel validation rules the field ports were mirroring.
//!
//! React's contracts are structural subsets of `ConnectionFormState` with plain
//! strings and setters. Rune's form is an immutable snapshot plus `TextEdit`
//! accessors owned by the host, so each value struct here mirrors the same
//! fields with `TextEdit`s; the setters live in the field ports' `on_vm`/
//! `on_*` callbacks. This module is now the single definition site: the field
//! ports re-export these types under their old local names, so no duplicate
//! enum or DTO remains.
//!
//! Defaults and validation come from React's `useTunnelFormState.ts` and
//! `useConnectionForm.ts` (ssh port `22`, http-proxy port `8080`, timeout `30`,
//! WebSocket mode `datazen_v1`, SSH auth `password`).

use std::rc::Rc;

use rune::TextEdit;

/// React `SshAuthMethod` (`password | private_key | agent`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SshAuthMethod {
    #[default]
    Password,
    PrivateKey,
    Agent,
}

impl SshAuthMethod {
    pub fn from_value(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.value() == value)
            .unwrap_or_default()
    }

    crate::ui::choice_labels! {
        pub fn value;
        /// i18n key for the kit option label.
        pub fn label;
        {
            Password => ("password", "newConn.authPassword"),
            PrivateKey => ("private_key", "newConn.authKey"),
            Agent => ("agent", "newConn.authAgent"),
        }
        pub(crate) const ALL: [Self; 3];
    }
}

/// React `HttpProxyTunnelFieldsValue['httpProxyScheme']`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HttpProxyScheme {
    #[default]
    Http,
    Https,
}

impl HttpProxyScheme {
    pub fn from_value(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.value() == value)
            .unwrap_or_default()
    }

    crate::ui::choice_labels! {
        pub fn value;
        pub fn label;
        {
            Http => ("http", "HTTP"),
            Https => ("https", "HTTPS"),
        }
        pub(crate) const ALL: [Self; 2];
    }
}

/// React `WebSocketTunnelFieldsValue['wsMode']`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WsMode {
    #[default]
    DatazenV1,
    RawBinary,
}

impl WsMode {
    /// The component's `onChange`: only the exact raw-binary value survives.
    pub fn from_value(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.value() == value)
            .unwrap_or_default()
    }

    crate::ui::choice_labels! {
        pub fn value;
        pub fn label;
        {
            DatazenV1 => ("datazen_v1", "newConn.wsModeDatazen"),
            RawBinary => ("raw_binary", "newConn.wsModeRaw"),
        }
        pub(crate) const ALL: [Self; 2];
    }
}

crate::state_macros::state_with_defaults! {
    /// Mirror of React `SshTunnelFieldsValue`. The former local name
    /// `SshFieldsState` is re-exported by `ssh_tunnel_fields` for existing callers.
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
    /// Mirror of React `HttpProxyTunnelFieldsValue` (former local `HttpProxyValue`).
    #[derive(Clone, Debug)]
    pub struct HttpProxyTunnelFieldsValue {
        pub host: TextEdit = TextEdit::new(""),
        pub port: TextEdit = TextEdit::new("8080"),
        pub scheme: HttpProxyScheme,
        /// Rune's Select needs its open state from the caller; React keeps it inside.
        pub scheme_open: bool,
        pub username: TextEdit = TextEdit::new(""),
        pub password: TextEdit = TextEdit::new(""),
        pub timeout: TextEdit = TextEdit::new("30"),
    }
}

crate::state_macros::state_with_defaults! {
    /// Mirror of React `WebSocketTunnelFieldsValue` (former local `WebSocketValue`).
    #[derive(Clone, Debug)]
    pub struct WebSocketTunnelFieldsValue {
        pub url: TextEdit = TextEdit::new(""),
        pub mode: WsMode,
        /// Rune's Select needs its open state from the caller; React keeps it inside.
        pub mode_open: bool,
        pub timeout: TextEdit = TextEdit::new("30"),
        pub auth_token: TextEdit = TextEdit::new(""),
    }
}

/// React `noOpTabFill`: a factory whose returned key handler fills nothing.
/// Rune key events come from the runtime, so the inner handler takes no event.
pub type TabFill = Rc<dyn Fn() + 'static>;

pub fn noop_tab_fill() -> TabFill {
    Rc::new(|| {})
}

/// The form-track fields a settings-editor adapter must also drive (the React
/// tester's `FORM_TRACK_FIELDS`, in declaration order).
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

// ---- Pure validation from React's form hooks --------------------------------

/// `isPositivePort` from `useTunnelFormState.ts`: non-empty, finite and > 0.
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

/// `validationErrors.wsUrl = t('newConn.required')` when the URL is blank.
pub fn is_ws_url_valid(url: &str) -> bool {
    !url.trim().is_empty()
}

/// The three `tunnelInlineValid` branches from `useTunnelFormState.ts`.
pub fn ssh_inline_valid(enabled: bool, host: &str, username: &str) -> bool {
    enabled && !host.trim().is_empty() && !username.trim().is_empty()
}

pub fn http_proxy_inline_valid(host: &str, port: &str) -> bool {
    !host.trim().is_empty() && is_positive_port(port)
}

pub fn websocket_inline_valid(url: &str) -> bool {
    is_ws_url_valid(url)
}

// Leftover L1 (removal stage): the three value structs exist only until the
// connection form owns the shared `ConnectionFormState` slice; then read the
// fields directly from that slice and drop these mirrors and their allows.
