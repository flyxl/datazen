//! T318: `tunnelFieldContracts` ports.
//!
//! The React tester pins contract completeness, defaults, normalization and the
//! no-op tab fill; those cases are mirrored here.

use datazen_ui::components::connection::tunnel_field_contracts::TunnelFieldChoice;
use datazen_ui::components::connection::ssh_tunnel_fields::{
    SshAuthMethod as PortSshAuthMethod, SshFieldsState,
};
use datazen_ui::components::connection::tunnel_field_contracts::{
    http_proxy_inline_valid, is_positive_port, is_ws_url_valid, noop_tab_fill, ssh_inline_valid,
    websocket_inline_valid, FORM_TRACK_FIELDS, HttpProxyScheme, HttpProxyTunnelFieldsValue,
    SshAuthMethod, SshTunnelFieldsValue, WebSocketTunnelFieldsValue, WsMode,
};
use datazen_ui::components::connection::websocket_tunnel_fields::WsMode as PortWsMode;

// ---- React tester: contract completeness ------------------------------------

#[test]
fn all_three_value_contracts_have_the_pinned_fields_and_defaults() {
    // React's `contractCompleteness` is a type-level assertion; Rust pins the
    // same fact by constructing each value and checking its defaults.
    let ssh = SshTunnelFieldsValue::default();
    let http = HttpProxyTunnelFieldsValue::default();
    let ws = WebSocketTunnelFieldsValue::default();

    assert_eq!(ssh.port.text, "22", "SSH port default matches the form hook");
    assert_eq!(ssh.jump_port.text, "22", "jump port default matches the form hook");
    assert_eq!(ssh.auth_method, SshAuthMethod::Password, "SSH auth default");
    assert_eq!(ssh.jump_auth_method, SshAuthMethod::Password, "jump auth default");
    assert!(!ssh.enabled && !ssh.jump_enabled, "both toggles default off");

    assert_eq!(http.port.text, "8080", "http proxy port default");
    assert_eq!(http.timeout.text, "30", "http proxy timeout default");
    assert_eq!(http.scheme, HttpProxyScheme::Http, "http proxy scheme default");

    assert_eq!(ws.timeout.text, "30", "WebSocket timeout default");
    assert_eq!(ws.mode, WsMode::DatazenV1, "WebSocket mode default");

    // The settings editor must still be able to drive the form-track fields.
    assert_eq!(FORM_TRACK_FIELDS.len(), 12);
    let pinned = [
        "supports_ssh", "enabled", "set_enabled", "jump_enabled", "set_jump_enabled",
        "jump_host", "jump_port", "jump_username", "jump_auth_method", "jump_password",
        "jump_key_path", "jump_passphrase",
    ];
    assert_eq!(FORM_TRACK_FIELDS, pinned, "React FORM_TRACK_FIELDS, snake_cased");
    // The nine value fields really live on the contract (the other three are
    // host ports). Constructing a non-default value proves each is writable.
    let _edited = SshTunnelFieldsValue {
        enabled: true,
        port: rune::TextEdit::new("2222".to_owned()),
        jump_enabled: true,
        jump_port: rune::TextEdit::new("2223".to_owned()),
        jump_host: rune::TextEdit::new("bastion.example".to_owned()),
        jump_username: rune::TextEdit::new("root".to_owned()),
        jump_auth_method: SshAuthMethod::Agent,
        jump_password: rune::TextEdit::new("secret".to_owned()),
        jump_key_path: rune::TextEdit::new("/keys/id_rsa".to_owned()),
        jump_passphrase: rune::TextEdit::new("phrase".to_owned()),
        ..SshTunnelFieldsValue::default()
    };
}

#[test]
fn contract_modules_keep_the_no_escape_hatch_rule() {
    // React's tester scans the four files for `any` / `@ts-ignore` / `unknown`
    // casts. The Rune parity rule is no bare unwrap/expect, no unsafe and no
    // fake async in the pure contract and hook modules.
    for (name, source) in [
        ("tunnel_field_contracts", include_str!("../src/components/connection/tunnel_field_contracts.rs")),
    ] {
        for banned in ["unwrap()", "expect(", "unsafe ", "std::thread", "tokio::"] {
            assert!(!source.contains(banned), "{name} must not use {banned}");
        }
    }
}

#[test]
fn field_ports_re_export_the_contract_without_duplicating_it() {
    for (name, source) in [
        ("ssh_tunnel_fields", include_str!("../src/components/connection/ssh_tunnel_fields.rs")),
        ("http_proxy_tunnel_fields", include_str!("../src/components/connection/http_proxy_tunnel_fields.rs")),
        ("websocket_tunnel_fields", include_str!("../src/components/connection/websocket_tunnel_fields.rs")),
    ] {
        assert!(source.contains("tunnel_field_contracts::"), "{name} uses the shared contract");
        assert!(!source.contains("pub enum SshAuthMethod"), "{name} has no local SSH enum");
        assert!(!source.contains("pub enum HttpProxyScheme"), "{name} has no local scheme enum");
        assert!(!source.contains("pub enum WsMode"), "{name} has no local WS enum");
    }
    // The re-exported names are the same types, not look-alikes.
    let from_contract = SshAuthMethod::PrivateKey;
    let from_port: PortSshAuthMethod = from_contract;
    assert_eq!(from_port, PortSshAuthMethod::PrivateKey);
    let ws_from_contract = WsMode::RawBinary;
    let ws_from_port: PortWsMode = ws_from_contract;
    assert_eq!(ws_from_port, PortWsMode::RawBinary);
    let _api_auth: datazen_ui_api::SshAuthMethod = from_port;
    let _api_scheme: datazen_ui_api::HttpProxyScheme = HttpProxyScheme::Https;
    let _api_mode: datazen_ui_api::WebSocketMode = ws_from_port;
    let _alias_check: SshFieldsState = SshTunnelFieldsValue::default();
}

// ---- Enum normalization and validation --------------------------------------

#[test]
fn enum_normalization_matches_the_react_onchange_rules() {
    // The field's loose selection decoder must not loosen stored or host data.
    for (value, auth) in [("password", SshAuthMethod::Password), ("private_key", SshAuthMethod::PrivateKey), ("agent", SshAuthMethod::Agent)] {
        assert_eq!(serde_json::to_string(&auth).unwrap(), format!("\"{value}\""));
        assert_eq!(serde_json::from_str::<datazen_ui_api::SshAuthMethod>(&format!("\"{value}\"")).unwrap(), auth);
    }
    for (value, scheme) in [("http", HttpProxyScheme::Http), ("https", HttpProxyScheme::Https)] {
        assert_eq!(serde_json::to_string(&scheme).unwrap(), format!("\"{value}\""));
        assert_eq!(serde_json::from_str::<datazen_ui_api::HttpProxyScheme>(&format!("\"{value}\"")).unwrap(), scheme);
    }
    for (value, mode) in [("datazen_v1", WsMode::DatazenV1), ("raw_binary", WsMode::RawBinary)] {
        assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{value}\""));
        assert_eq!(serde_json::from_str::<datazen_ui_api::WebSocketMode>(&format!("\"{value}\"")).unwrap(), mode);
    }
    for invalid in ["", "bogus", "PASSWORD", "privateKey", "rawBinary", "HTTP", "  https "] {
        let raw = serde_json::to_string(invalid).unwrap();
        assert!(serde_json::from_str::<datazen_ui_api::SshAuthMethod>(&raw).is_err());
        assert!(serde_json::from_str::<datazen_ui_api::HttpProxyScheme>(&raw).is_err());
        assert!(serde_json::from_str::<datazen_ui_api::WebSocketMode>(&raw).is_err());
    }

    assert_eq!(SshAuthMethod::from_value("private_key"), SshAuthMethod::PrivateKey);
    assert_eq!(SshAuthMethod::from_value("agent"), SshAuthMethod::Agent);
    assert_eq!(SshAuthMethod::from_value("password"), SshAuthMethod::Password);
    assert_eq!(SshAuthMethod::from_value("bogus"), SshAuthMethod::Password);
    for method in [
        SshAuthMethod::Password,
        SshAuthMethod::PrivateKey,
        SshAuthMethod::Agent,
    ] {
        assert_eq!(SshAuthMethod::from_value(method.value()), method);
    }

    assert_eq!(HttpProxyScheme::from_value("https"), HttpProxyScheme::Https);
    assert_eq!(HttpProxyScheme::from_value("http"), HttpProxyScheme::Http);
    assert_eq!(HttpProxyScheme::from_value("bogus"), HttpProxyScheme::Http);

    assert_eq!(WsMode::from_value("raw_binary"), WsMode::RawBinary);
    assert_eq!(WsMode::from_value("bogus"), WsMode::DatazenV1);
    for mode in [WsMode::DatazenV1, WsMode::RawBinary] {
        assert_eq!(WsMode::from_value(mode.value()), mode);
    }
}

#[test]
fn validation_rules_match_the_react_form_hooks() {
    assert!(!is_positive_port(""), "empty port");
    assert!(!is_positive_port("  "), "whitespace port");
    assert!(!is_positive_port("abc"), "non-numeric port");
    assert!(!is_positive_port("0"), "zero port");
    assert!(!is_positive_port("-1"), "negative port");
    assert!(is_positive_port("5432"), "valid port");
    assert!(is_positive_port(" 8080 "), "trimmed valid port");

    assert!(!is_ws_url_valid(""), "blank URL");
    assert!(!is_ws_url_valid("  "), "whitespace URL");
    assert!(is_ws_url_valid("wss://relay.example.com/v1"), "real URL");

    assert!(!ssh_inline_valid(false, "db.example", "root"), "disabled SSH");
    assert!(!ssh_inline_valid(true, "  ", "root"), "blank SSH host");
    assert!(!ssh_inline_valid(true, "db.example", " "), "blank SSH user");
    assert!(ssh_inline_valid(true, "db.example", "root"), "complete SSH");

    assert!(!http_proxy_inline_valid("", "8080"), "blank proxy host");
    assert!(!http_proxy_inline_valid("proxy", "0"), "bad proxy port");
    assert!(http_proxy_inline_valid("proxy", "8080"), "complete proxy");

    assert_eq!(websocket_inline_valid("wss://relay"), is_ws_url_valid("wss://relay"));
}

#[test]
fn noop_tab_fill_is_harmless() {
    let fill = noop_tab_fill();
    let inner = fill.clone();
    inner();
    fill();
}
