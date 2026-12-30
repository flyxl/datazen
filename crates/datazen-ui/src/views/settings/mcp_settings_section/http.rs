use super::*;
use crate::ui::button::KeyedButton;
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography::KitText;

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The Streamable HTTP listener's setting row.
    pub(super) fn http_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let dark = self.dark;

        let mut block = layout::stack("mcp-http-block", 12.0);

        // The enable card: label + hint left, the switch right.
        let mut card = layout::full_row("mcp-http-enable-card")
            .px(12.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .flex_wrap()
            .framed(k, k.radius.md, k.c.surface_base);
        card = card.child(
            layout::split_column("mcp-http-enable-meta")
                .gap(2.0)
                .child(k.base_text(t("mcp.http.enable"), TEXT_SM))
                .child(k.muted_text(t("mcp.http.enableHint"), TEXT_XS).wrap()),
        );
        let http_checked = state
            .http_status
            .as_ref()
            .map(|s| s.enabled)
            .unwrap_or_else(|| state.settings.mcp_http_enabled.unwrap_or(false));
        let mut switch = Switch::new("mcp-http-toggle", http_checked)
            .label(t("mcp.http.enable"))
            .hide_label();
        if state.http_toggling {
            switch = switch.disabled(true);
        } else if let Some(f) = &self.callbacks.on_toggle_http {
            let f = Rc::clone(f);
            let next = !http_checked;
            switch = switch.on_toggle(move |s: &mut S| f(s, next));
        }
        card = card.child(switch.build(k));
        block = block.child(card);

        // The port row: label + field + apply + hint.
        let port_lens = Rc::clone(&self.http_port_edit);
        let port_input = TextField::new("mcp-http-port", &state.http_port)
            .width(128.0)
            .placeholder("0")
            .on_edit::<S>(move |s: &mut S| port_lens(s));
        let port_field_col = col()
            .key("mcp-http-port-wrap")
            .gap(4.0)
            .child(k.muted_text(t("mcp.http.port"), TEXT_XS))
            .child(port_input.build(dark));
        let mut apply = Button::new(t("mcp.http.applyPort"))
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Regular);
        if state.http_toggling {
            apply = apply.state(State::Disabled).disabled(true);
        } else if let Some(f) = &self.callbacks.on_apply_port {
            let f = Rc::clone(f);
            apply = apply.on_press(move |s: &mut S| f(s));
        }
        let port_row = layout::full_row("mcp-http-port-row")
            .gap(8.0)
            .items_end()
            .flex_wrap()
            .child(port_field_col)
            .child(apply.build_keyed(k, "mcp-http-apply-port"))
            .child(
                k.muted_text(t("mcp.http.portHint"), TEXT_XS)
                    .key("mcp-http-port-hint")
                    .grow(1.0)
                    .min_w(280.0)
                    .wrap(),
            );
        block = block.child(port_row);

        // The status line: dot + running/stopped + the URL.
        let http_running = state.http_status.as_ref().is_some_and(|s| s.running);
        let mut status_line = layout::control_group("mcp-http-status", 8.0).child(status_dot(
            k,
            http_running,
            if http_running {
                t("mcp.http.running")
            } else {
                t("mcp.http.stopped")
            },
            "mcp-http-status-dot",
        ));
        if let Some(url) = state.http_status.as_ref().and_then(|s| s.url.as_deref()) {
            status_line = status_line.child(crate::ui::typography::code(k, url.to_owned()));
        }
        block = block.child(status_line);
        if http_running {
            if let Some(port) = state.http_status.as_ref().and_then(|s| s.port) {
                let i18n = UseI18n::new();
                block = block.child(
                    k.muted_text(
                        i18n.t_with_params("mcp.http.actualPort", &[("port", &port.to_string())]),
                        TEXT_XS,
                    )
                    .key("mcp-http-actual-port"),
                );
            }
        }

        // The token card.
        let mut token_card = layout::full_column("mcp-http-token-card")
            .padding(12.0)
            .gap(8.0)
            .framed(k, k.radius.md, k.c.surface_base);
        let token_head = layout::aligned_row("mcp-http-token-head", 8.0)
            .justify_between()
            .flex_wrap()
            .child(
                k.muted_text(
                    state
                        .http_status
                        .as_ref()
                        .and_then(|s| s.token_last4.as_deref())
                        .map(|last4| {
                            let i18n = UseI18n::new();
                            i18n.t_with_params("mcp.http.tokenLast4", &[("last4", last4)])
                        })
                        .unwrap_or_else(|| t("mcp.http.noToken").to_owned()),
                    TEXT_XS,
                )
                .wrap(),
            );
        let regenerate_label = if state
            .http_status
            .as_ref()
            .is_some_and(|s| s.token_configured)
        {
            t("mcp.http.regenerateToken")
        } else {
            t("mcp.http.generateToken")
        };
        let mut regenerate = Button::new(regenerate_label)
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Regular);
        if state.http_toggling {
            regenerate = regenerate.state(State::Disabled).disabled(true);
        } else if let Some(f) = &self.callbacks.on_regenerate_token {
            let f = Rc::clone(f);
            regenerate = regenerate.on_press(move |s: &mut S| f(s));
        }
        token_card =
            token_card.child(token_head.child(regenerate.build_keyed(k, "mcp-http-regenerate")));

        if let Some(token) = state.http_token.as_deref() {
            token_card = token_card.child(
                text(t("mcp.http.tokenOnce"))
                    .key("mcp-http-token-once")
                    .font(TextStyle {
                        weight: 500.0,
                        ..TEXT_XS
                    })
                    .color(k.c.warning.fg),
            );
            // The read-only token display: a plain TextEdit the field
            // renders unfocusable (React's readOnly input).
            let token_edit = TextEdit::new(token.to_owned());
            let token_field = TextField::new("mcp-http-token", &token_edit).disabled(true);
            let mut copy = Button::new(if state.copied(self.now) {
                t("mcp.http.copied")
            } else {
                t("mcp.http.copyToken")
            })
            .variant(ButtonVariant::Outline) // React secondary
            .control_size(ControlSize::Regular);
            if let Some(f) = &self.callbacks.on_copy_token {
                let f = Rc::clone(f);
                copy = copy.on_press_tx(move |s: &mut S, tx: &mut Tx| f(s, tx));
            }
            token_card = token_card.child(
                row()
                    .key("mcp-http-token-row")
                    .gap(8.0)
                    .child(token_field.build(dark).grow(1.0).min_w(0.0))
                    .child(copy.build_keyed(k, "mcp-http-copy")),
            );
        }
        block = block.child(token_card);

        if let Some(message) = &state.http_error {
            block = block.child(error_line(k, "mcp-http-error", message));
        }

        setting_row(
            k,
            layer,
            "mcp-http-row".to_owned(),
            t("mcp.http.title"),
            Some(t("mcp.http.description")),
            block,
        )
    }
}
