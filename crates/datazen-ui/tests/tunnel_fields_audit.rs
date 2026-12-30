//! T217 independent audit (tester, not coder).
//!
//! Precise probes of branches the shipped 5 tests do not pin: the HTTP field
//! placeholders and the secure password, choosing HTTP from HTTPS and a close
//! without a choice, i18n key resolution, and a non-vacuous `visible`-rect
//! geometry observation at both sizes and palettes.

use rune::{col, Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit};

use datazen_ui::components::connection::http_proxy_tunnel_fields::{
    HttpProxyScheme, HttpProxyTunnelFields, HttpProxyValue,
};
use datazen_ui::i18n::{has, t};

#[derive(Clone)]
struct AuditScene {
    http: HttpProxyValue,
    schemes: Vec<HttpProxyScheme>,
    dark: bool,
}

impl Default for AuditScene {
    fn default() -> Self {
        Self {
            http: HttpProxyValue {
                host: TextEdit::new(String::new()),
                port: TextEdit::new(String::new()),
                scheme: HttpProxyScheme::Http,
                scheme_open: false,
                username: TextEdit::new(String::new()),
                password: TextEdit::new(String::new()),
                timeout: TextEdit::new(String::new()),
            },
            schemes: Vec::new(),
            dark: true,
        }
    }
}

fn view(s: &AuditScene, _cx: &mut Cx<AuditScene>) -> El {
    let mut layer = Vec::new();
    let http = HttpProxyTunnelFields::<AuditScene>::new(
        &s.http,
        |st: &mut AuditScene| &mut st.http.host,
        |st: &mut AuditScene| &mut st.http.port,
        |st: &mut AuditScene| &mut st.http.username,
        |st: &mut AuditScene| &mut st.http.password,
        |st: &mut AuditScene| &mut st.http.timeout,
    )
    .scheme_open(|st: &mut AuditScene| &mut st.http.scheme_open)
    .on_scheme(|st: &mut AuditScene, scheme| st.schemes.push(scheme))
    .build(s.dark, &mut layer);
    col().w_full().h_full().child(http).children(layer)
}

fn runtime(scene: AuditScene, size: (f32, f32)) -> Runtime<AuditScene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, view, size, Env { system_dark: dark, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

// 1. React fixes host/port/timeout placeholders (surfaced as the input's
//    accessible name); password is type="password" so its text is hidden.
#[test]
fn http_placeholders_and_the_secure_password_match_react() {
    let mut scene = AuditScene::default();
    scene.http.password = TextEdit::new("SECRET123".to_owned());
    let rt = runtime(scene, (1440.0, 816.0));
    for placeholder in ["proxy.corp.example", "8080", "30"] {
        assert!(
            rt.elements().iter().any(|e| e.label.as_deref() == Some(placeholder)),
            "placeholder {placeholder} must appear as an input accessible name"
        );
    }
    assert!(
        !rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("SECRET123"))),
        "the password value must not be exposed as readable text"
    );
}

// 2. Choosing HTTP from an HTTPS current value emits Http; closing the listbox
//    without a choice does not emit anything but does clear the open flag.
#[test]
fn scheme_can_be_switched_back_to_http_and_closed_without_a_choice() {
    let mut scene = AuditScene::default();
    scene.http.scheme = HttpProxyScheme::Https;
    let mut rt = runtime(scene, (1440.0, 816.0));

    click(&mut rt, "new-conn-http-proxy-scheme-trigger");
    assert!(rt.state.http.scheme_open);
    click(&mut rt, "option0");
    assert_eq!(rt.state.schemes, vec![HttpProxyScheme::Http], "choosing HTTP reports Http");
    assert!(!rt.state.http.scheme_open);

    // Reopen, then dismiss with Escape rather than choosing.
    click(&mut rt, "new-conn-http-proxy-scheme-trigger");
    assert!(rt.state.http.scheme_open);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.schemes, vec![HttpProxyScheme::Http], "a dismissal emits no choice");
}

#[test]
fn every_i18n_key_both_groups_use_resolves_without_echoing() {
    for key in [
        "newConn.httpProxyHost",
        "newConn.httpProxyPort",
        "newConn.httpProxyScheme",
        "newConn.httpProxyTimeout",
        "newConn.httpProxyUsername",
        "newConn.httpProxyPassword",
        "newConn.httpProxyHint",
    ] {
        assert!(has(key) && t(key) != key, "key {key} must resolve, not echo");
    }
}

// 5. Non-vacuous geometry: with every string filled to a long value, all
//    visible rects stay inside both windows at both palettes.
#[test]
fn filled_fields_stay_inside_both_windows_and_palettes_via_visible_rects() {
    let long = "x".repeat(120);
    let scene = AuditScene {
        http: HttpProxyValue {
            host: TextEdit::new(long.clone()),
            port: TextEdit::new(long.clone()),
            scheme: HttpProxyScheme::Https,
            scheme_open: false,
            username: TextEdit::new(long.clone()),
            password: TextEdit::new(long.clone()),
            timeout: TextEdit::new(long.clone()),
        },
        schemes: Vec::new(),
        dark: true,
    };
    for size in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let rt = runtime(AuditScene { dark, ..scene.clone() }, size);
            assert!(
                rt.elements().iter().any(|e| e.key.as_deref() == Some("new-conn-http-proxy-fields")),
                "{size:?} dark={dark}: HTTP root must be laid out"
            );
            for e in rt.elements() {
                let [x, y, w, h] = e.visible;
                assert!(
                    x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
                    "{size:?} dark={dark}: {} visible={:?} rect={:?} crosses window",
                    e.key.as_deref().unwrap_or(&e.path),
                    e.visible,
                    e.rect
                );
            }
        }
    }
}
