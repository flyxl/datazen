
use crate::ui::prelude::*;
use std::rc::Rc;

use datazen_ui_api::{types::SavedTunnelSummary, SavedTunnelKind};
use rune::TextEdit;

use crate::ui::banner::{Banner, BannerElement, BannerVariant};
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::label::Label;

const DEFAULT_TARGET_HOST: &str = "127.0.0.1";

const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0);
fn is_valid_port(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    match trimmed.parse::<f64>() {
        Ok(port) => port.fract() == 0.0 && port > 0.0 && port <= 65535.0,
        Err(_) => false,
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, PartialEq)]
    pub struct TunnelTestDialogState {
        pub open: bool,
        pub tunnel: Option<SavedTunnelSummary>,
        pub host: TextEdit = TextEdit::new(DEFAULT_TARGET_HOST.to_owned()),
        pub port: TextEdit,
        pub running: bool,
        pub elapsed_ms: Option<u64>,
        pub error: Option<String>,
    }
}

impl TunnelTestDialogState {
    pub fn open_changed(&mut self, open: bool, tunnel: Option<&SavedTunnelSummary>) {
        self.open = open;
        self.tunnel = tunnel.cloned();
        if !open {
            return;
        }
        self.host = TextEdit::new(DEFAULT_TARGET_HOST.to_owned());
        self.port = TextEdit::default();
        self.running = false;
        self.elapsed_ms = None;
        self.error = None;
    }

    pub fn host_missing(&self) -> bool {
        self.host.text.trim().is_empty()
    }

    pub fn port_missing(&self) -> bool {
        !is_valid_port(&self.port.text)
    }

    pub fn invalid(&self) -> bool {
        self.host_missing() || self.port_missing()
    }

    pub fn run_gate(&self) -> bool {
        self.tunnel.is_some() && !self.invalid() && !self.running
    }

    pub fn begin_run(&mut self) {
        self.running = true;
        self.elapsed_ms = None;
        self.error = None;
    }

    pub fn run_request(&self) -> Option<(String, String, u16)> {
        if !self.run_gate() {
            return None;
        }
        let id = self.tunnel.as_ref()?.id.clone();
        let host = self.host.text.trim().to_owned();
        let port = self.port.text.trim().parse::<f64>().ok()?;
        Some((id, host, port as u16))
    }

    pub fn note_success(&mut self, elapsed_ms: u64) {
        self.running = false;
        self.elapsed_ms = Some(elapsed_ms);
    }

    pub fn note_failure(&mut self, message: &str) {
        self.running = false;
        self.error = Some(if message.is_empty() {
            t("common.operationFailed").to_owned()
        } else {
            message.to_owned()
        });
    }

    pub fn scope_key(&self) -> &'static str {
        match self.tunnel.as_ref().map(|t| t.kind) {
            Some(SavedTunnelKind::Ssh) => "settings.tunnels.test.scope.ssh",
            Some(SavedTunnelKind::HttpProxy) => "settings.tunnels.test.scope.httpProxy",
            _ => "settings.tunnels.test.scope.websocket",
        }
    }

    pub fn success_line(&self) -> Option<String> {
        self.elapsed_ms
            .map(|ms| t("settings.tunnels.test.success").replace("{ms}", &ms.to_string()))
    }

    pub fn target_hint(&self) -> Option<&'static str> {
        if self.host_missing() {
            Some("settings.tunnels.test.hostRequired")
        } else if self.port_missing() {
            Some("settings.tunnels.test.portRequired")
        } else {
            None
        }
    }
}

pub struct TunnelTestDialog<'a, S: 'static> {
    state: &'a TunnelTestDialogState,
    dark: bool,
    dialog_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TunnelTestDialogState>,
    on_close: Option<Rc<dyn Fn(&mut S)>>,
    on_run: Option<Rc<dyn Fn(&mut S, &str, &str, u16)>>,
}

fn host_edit_of<S: 'static>(
    dialog_edit: &Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TunnelTestDialogState>,
) -> Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit> {
    let dialog_edit = Rc::clone(dialog_edit);
    Rc::new(move |s: &mut S| &mut dialog_edit(s).host)
}

fn port_edit_of<S: 'static>(
    dialog_edit: &Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TunnelTestDialogState>,
) -> Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit> {
    let dialog_edit = Rc::clone(dialog_edit);
    Rc::new(move |s: &mut S| &mut dialog_edit(s).port)
}

impl<'a, S: 'static> TunnelTestDialog<'a, S> {
    pub fn new(
        state: &'a TunnelTestDialogState,
        dark: bool,
        dialog_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TunnelTestDialogState + 'static,
    ) -> Self {
        let dialog_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TunnelTestDialogState> =
            Rc::new(dialog_edit);
        Self {
            state,
            dark,
            dialog_edit,
            on_close: None,
            on_run: None,
        }
    }

    crate::ui::callbacks! {
        on_close(&mut S);
        on_run(&mut S, &str, &str, u16);
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) {
        let state = self.state;
        if !state.open {
            return;
        }
        let name = state.tunnel.as_ref().map(|t| t.name.as_str()).unwrap_or("");
        let description = t("settings.tunnels.test.description").replace("{name}", name);

        let mut dialog = Dialog::new("tunnel-test-dialog", t("settings.tunnels.test.title"))
            .open(true)
            .width(576.0)
            .fit()
            .body_max_height(340.0)
            .description(description);
        {
            let running = state.running;
            let on_close = self.on_close.clone();
            dialog = dialog.on_close(move |s: &mut S| {
                if running {
                    return;
                }
                if let Some(on_close) = &on_close {
                    on_close(s);
                }
            });
        }

        let mut body = col().key("tunnel-test-body").w_full().gap(12.0);

        let mut grid = row().key("tunnel-test-grid").w_full().gap(12.0);
        let mut host_block = crate::ui::layout::flexible_stack("tunnel-test-host-block", 6.0);
        host_block = host_block.child(
            Label::new(
                "tunnel-test-host-label",
                t("settings.tunnels.test.targetHost"),
            )
            .required(true)
            .build(self.dark),
        );
        {
            let host_edit = host_edit_of::<S>(&self.dialog_edit);
            let field = TextField::standard("tunnel-test-host", &state.host)
                .height(40.0)
                .w_full()
                .text_style(TextStyle::new(13.0, 500.0).lh(20.0).mono())
                .pad_x(12.0)
                .placeholder(DEFAULT_TARGET_HOST)
                .label(t("settings.tunnels.test.targetHost"))
                .on_edit::<S>(move |s: &mut S| host_edit(s));
            host_block = host_block.child(field.build(self.dark));
        }
        grid = grid.child(host_block.grow(1.0));

        let mut port_block = crate::ui::layout::flexible_stack("tunnel-test-port-block", 6.0);
        port_block = port_block.child(
            Label::new(
                "tunnel-test-port-label",
                t("settings.tunnels.test.targetPort"),
            )
            .required(true)
            .build(self.dark),
        );
        {
            let port_edit = port_edit_of::<S>(&self.dialog_edit);
            let field = TextField::standard("tunnel-test-port", &state.port)
                .height(40.0)
                .w_full()
                .text_style(TextStyle::new(13.0, 500.0).lh(20.0).mono())
                .pad_x(12.0)
                .placeholder("5432")
                .label(t("settings.tunnels.test.targetPort"))
                .on_edit::<S>(move |s: &mut S| port_edit(s));
            port_block = port_block.child(field.build(self.dark));
        }
        grid = grid.child(port_block.grow(1.0));
        body = body.child(grid);

        body = body.child(
            k.muted_text(t(state.scope_key()).to_owned(), TEXT_11.lh(16.5))
                .key("tunnel-test-scope")
                .wrap(),
        );
        body = body.child(
            k.muted_text(
                t("settings.tunnels.test.scope.general").to_owned(),
                TEXT_11.lh(16.5),
            )
            .key("tunnel-test-scope-general")
            .wrap(),
        );

        if let Some(line) = state.success_line() {
            body = body.child(
                k.success_text(line, TEXT_XS)
                    .key("tunnel-test-success")
                    .role("status"),
            );
        }
        if let Some(error) = &state.error {
            let line = t("settings.tunnels.test.failed").replace("{error}", error);
            if let Some(banner) = Banner::new("tunnel-test-error", line)
                .variant(BannerVariant::Plain)
                .as_element(BannerElement::P)
                .build(k)
            {
                body = body.child(banner);
            }
        }
        body.push_some(state.target_hint(), |key| {
            k.muted_text(t(key).to_owned(), TEXT_11.lh(16.5))
                .key("tunnel-test-target-hint")
                .wrap()
        });
        dialog = dialog.child(body);

        let running = state.running;
        let close_handler = self.on_close;
        let close_press = close_handler.clone();
        let close = button::large(t("common.close"), ButtonVariant::Outline)
            .disabled(running)
            .on_press(move |s: &mut S| {
                if let Some(on_close) = close_press.as_ref().filter(|_| !running) {
                    on_close(s);
                }
            })
            .build(k)
            .h(36.0)
            .key("tunnel-test-close");
        let close = focused_enter(close, "tunnel-test-close".into(), move |s, _| {
            if let Some(on_close) = close_handler.as_ref().filter(|_| !running) {
                on_close(s);
            }
        });

        let request_probe = {
            let on_run = self.on_run;
            let edit = self.dialog_edit;
            move |s: &mut S| {
                let Some(on_run) = &on_run else { return };
                let dialog = edit(s);
                if let Some((id, host, port)) = dialog.run_request() {
                    dialog.begin_run();
                    on_run(s, &id, &host, port);
                }
            }
        };
        let run_press = request_probe.clone();
        let run = button::large(
            if running {
                t("settings.tunnels.test.running")
            } else {
                t("settings.tunnels.test.run")
            },
            ButtonVariant::Submit,
        )
        .disabled(state.invalid() || running)
        .on_press(run_press)
        .build(k)
        .h(36.0)
        .key("tunnel-test-run");
        let run = focused_enter(run, "tunnel-test-run".into(), move |s, _| request_probe(s));
        dialog = dialog.footer(close).footer(run);
        dialog.build(k, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> SavedTunnelSummary {
        SavedTunnelSummary {
            id: "t-1".to_owned(),
            name: "Prod Bastion".to_owned(),
            kind: SavedTunnelKind::Ssh,
        }
    }

    fn summary_kind(kind: SavedTunnelKind) -> SavedTunnelSummary {
        SavedTunnelSummary { kind, ..summary() }
    }

    fn opened() -> TunnelTestDialogState {
        let mut state = TunnelTestDialogState::default();
        state.open_changed(true, Some(&summary()));
        state
    }

    #[test]
    fn the_open_resets_the_form() {
        let mut state = opened();
        state.host.text = "  10.0.0.5 ".to_owned();
        state.port.text = "5432".to_owned();
        state.running = true;
        state.elapsed_ms = Some(42);
        state.error = Some("stale".to_owned());
        state.open_changed(true, Some(&summary()));
        assert_eq!(state.host.text, "127.0.0.1", "host back to the default");
        assert_eq!(state.port.text, "", "port blank again");
        assert!(!state.running);
        assert_eq!(state.elapsed_ms, None);
        assert_eq!(state.error, None);
        state.port.text = "5432".to_owned();
        state.open_changed(false, None);
        assert_eq!(state.port.text, "5432");
        assert!(!state.open);
        let fresh = TunnelTestDialogState::default();
        assert_eq!(fresh.host.text, "127.0.0.1");
        assert_eq!(fresh.port.text, "");
    }

    #[test]
    fn the_port_guard() {
        for (value, ok) in [
            ("5432", true),
            (" 5432 ", true),
            ("65535", true),
            ("1e2", true),
            ("", false),
            ("   ", false),
            ("0", false),
            ("-1", false),
            ("65536", false),
            ("12.5", false),
            ("abc", false),
        ] {
            assert_eq!(is_valid_port(value), ok, "port {value:?}");
        }
    }

    #[test]
    fn the_target_hint_prefers_the_host() {
        let mut state = opened();
        state.host.text = "".to_owned();
        state.port.text = "5432".to_owned();
        assert_eq!(
            state.target_hint(),
            Some("settings.tunnels.test.hostRequired")
        );
        state.host.text = "db.internal".to_owned();
        state.port.text = "".to_owned();
        assert_eq!(
            state.target_hint(),
            Some("settings.tunnels.test.portRequired")
        );
        state.port.text = "5432".to_owned();
        assert_eq!(state.target_hint(), None);
        assert!(!state.invalid());
        state.host.text = " ".to_owned();
        assert!(state.invalid());
    }

    #[test]
    fn the_run_gate_refuses_every_refusal() {
        let mut state = opened();
        state.port.text = "5432".to_owned();
        assert!(state.run_gate(), "a valid form runs");
        state.tunnel = None;
        assert!(!state.run_gate());
        state = opened();
        state.port.text = "5432".to_owned();
        state.host.text = " ".to_owned();
        assert!(!state.run_gate());
        state = opened();
        state.port.text = "5432".to_owned();
        state.begin_run();
        assert!(state.running);
        assert!(!state.run_gate(), "no double run");
    }

    #[test]
    fn the_run_request_trims_the_host_and_parses_the_port() {
        let mut state = opened();
        state.host.text = "  10.0.0.9  ".to_owned();
        state.port.text = "5432".to_owned();
        assert_eq!(
            state.run_request().map(|(_, h, p)| (h, p)),
            Some(("10.0.0.9".to_owned(), 5432))
        );
        state.port.text = "1e2".to_owned();
        assert_eq!(state.run_request().map(|(_, _, p)| p), Some(100));
        state.host.text = "   ".to_owned();
        assert_eq!(state.run_request(), None);
        state.host.text = "db".to_owned();
        state.port.text = "abc".to_owned();
        assert_eq!(state.run_request(), None);
    }

    #[test]
    fn the_answers_settle_the_run() {
        let mut state = opened();
        state.port.text = "5432".to_owned();
        state.begin_run();
        state.note_success(1234);
        assert!(!state.running);
        assert_eq!(state.elapsed_ms, Some(1234));
        assert_eq!(
            state.success_line(),
            Some(t("settings.tunnels.test.success").replace("{ms}", "1234"))
        );
        state.begin_run();
        assert_eq!(state.elapsed_ms, None);
        assert_eq!(state.success_line(), None);
        state.note_failure("connect ECONNREFUSED");
        assert!(!state.running);
        assert_eq!(state.error.as_deref(), Some("connect ECONNREFUSED"));
        assert_eq!(state.elapsed_ms, None);
    }

    #[test]
    fn a_blank_failure_falls_back_to_the_generic_sentence() {
        let mut state = opened();
        state.begin_run();
        state.note_failure("");
        assert_eq!(state.error.as_deref(), Some(t("common.operationFailed")));
        assert!(!state.running);
    }

    #[test]
    fn the_scope_key_follows_the_kind() {
        let mut state = TunnelTestDialogState::default();
        assert_eq!(state.scope_key(), "settings.tunnels.test.scope.websocket");
        state.open_changed(true, Some(&summary_kind(SavedTunnelKind::Ssh)));
        assert_eq!(state.scope_key(), "settings.tunnels.test.scope.ssh");
        state.open_changed(true, Some(&summary_kind(SavedTunnelKind::HttpProxy)));
        assert_eq!(state.scope_key(), "settings.tunnels.test.scope.httpProxy");
        state.open_changed(true, Some(&summary_kind(SavedTunnelKind::WebSocket)));
        assert_eq!(state.scope_key(), "settings.tunnels.test.scope.websocket");
        state.open_changed(true, None);
        assert_eq!(state.scope_key(), "settings.tunnels.test.scope.websocket");
    }
}
