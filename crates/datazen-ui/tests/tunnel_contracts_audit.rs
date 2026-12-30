//! T318 independent audit: tunnel contracts.
//!
//! Probes guard branches the coder's suite does not: numeric parsing on
//! realistic port strings and the inline-valid guards' exact branches.

use datazen_ui::components::connection::tunnel_field_contracts::{
    http_proxy_inline_valid, is_positive_port, ssh_inline_valid, websocket_inline_valid,
};

/// Numeric/edge port strings: trim, scientific notation and finite checks
/// follow JS `Number()` for the forms a port field realistically receives.
#[test]
fn port_validation_covers_realistic_numeric_forms() {
    assert!(is_positive_port("5432"));
    assert!(is_positive_port(" 5432 "));
    assert!(is_positive_port("1e3"));
    assert!(is_positive_port("443.5"));
    assert!(!is_positive_port("0"));
    assert!(!is_positive_port("-1"));
    assert!(!is_positive_port("NaN"));
    assert!(!is_positive_port("Infinity"));
    assert!(!is_positive_port("12abc"));
}

/// The three inline-valid guards use the exact React branch conditions.
#[test]
fn inline_valid_guards_match_react_branches() {
    assert!(ssh_inline_valid(true, "h", "u"));
    assert!(!ssh_inline_valid(false, "h", "u"));
    assert!(!ssh_inline_valid(true, "", "u"));
    assert!(!ssh_inline_valid(true, "h", ""));
    assert!(http_proxy_inline_valid("proxy", "8080"));
    assert!(!http_proxy_inline_valid("proxy", "0"));
    assert!(websocket_inline_valid("wss://relay"));
    assert!(!websocket_inline_valid("   "));
}
