//! Port of `packages/frontend/src/components/connection/WebSocketTunnelFields.tsx`.
//!
//! React renders four controlled inputs (URL, mode, timeout, auth token) plus a
//! localized hint. The mode is a two-option select whose `onChange` normalizes
//! anything but `"raw_binary"` back to `"datazen_v1"`; [`WsMode::from_value`]
//! keeps that exact rule. There is deliberately no validation-error node: React
//! renders none. The form owns `validationErrors.wsUrl` (`newConn.required`),
//! and [`is_ws_url_valid`] mirrors that form rule as a pure helper so a caller
//! can pin it without inventing a test id.
//!
//! ## Contract
//!
//! [`WebSocketValue`] is `WebSocketTunnelFieldsValue` re-exported from
//! `tunnel_field_contracts`, the single definition site; the mode normalization
//! and URL validation helpers live there too. Existing callers keep the old
//! local names; remove the re-export when they import the contract directly.
//!
//! ## Keys (React `data-testid` preserved)
//!
//! `new-conn-ws-fields`, `new-conn-ws-url`, `new-conn-ws-mode`,
//! `new-conn-ws-timeout`, `new-conn-ws-token`. The hint has no React test id;
//! `new-conn-ws-hint` follows the sibling `new-conn-http-proxy-hint` key so it
//! can be observed in the runtime tree.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use super::tunnel_controls::{field_block, field_pair, BoolFn, Choice, EditFn, Input};

const ROOT: &str = "new-conn-ws-fields";

pub use super::tunnel_field_contracts::{
    is_ws_url_valid, TunnelFieldChoice, WebSocketTunnelFieldsValue as WebSocketValue, WsMode,
};

type ModeFn<S> = Rc<dyn Fn(&mut S, WsMode) + 'static>;

/// Builder for the ported field group. `S` owns the text edits and handles the
/// mode change; no IPC or network call happens here.
pub struct WebSocketTunnelFields<'a, S: 'static> {
    value: &'a WebSocketValue,
    url: EditFn<S>,
    timeout: EditFn<S>,
    auth_token: EditFn<S>,
    mode_open: Option<BoolFn<S>>,
    on_mode: Option<ModeFn<S>>,
}

impl<'a, S: 'static> WebSocketTunnelFields<'a, S> {
    pub fn new(
        value: &'a WebSocketValue,
        url: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        timeout: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        auth_token: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            value,
            url: Rc::new(url),
            timeout: Rc::new(timeout),
            auth_token: Rc::new(auth_token),
            mode_open: None,
            on_mode: None,
        }
    }

    crate::ui::callbacks! {
        mode_open<'b>(&'b mut S) -> &'b mut bool;
        on_mode(&mut S, WsMode);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let value = self.value;
        let mut root = layout::stack(ROOT, 12.0);

        let url = field_block(
            "new-conn-ws-url",
            "newConn.wsUrl",
            "wss://relay.example.com/v1/tunnel",
            &value.url,
            self.url,
            Input::Required,
            dark,
        );
        root = root.child(url);

        let mode = Choice {
            key: "new-conn-ws-mode",
            label: "newConn.wsMode",
            required: false,
            options: WsMode::ALL.map(|item| (item.value(), t(item.label()))),
            current: value.mode.value(),
            open: value.mode_open,
            access: self.mode_open,
            choose: self.on_mode,
            decode: WsMode::from_value,
        }
        .build(dark, layer);
        let timeout = field_block(
            "new-conn-ws-timeout",
            "newConn.wsTimeout",
            "30",
            &value.timeout,
            self.timeout,
            Input::Optional,
            dark,
        );
        root = root.child(field_pair(mode, timeout));

        let token = field_block(
            "new-conn-ws-token",
            "newConn.wsAuthToken",
            "",
            &value.auth_token,
            self.auth_token,
            Input::Secret,
            dark,
        );
        root = root.child(token);
        root.child(
            crate::ui::typography::caption(k, t("newConn.wsHint"))
                .key("new-conn-ws-hint")
                .wrap(),
        )
    }
}
