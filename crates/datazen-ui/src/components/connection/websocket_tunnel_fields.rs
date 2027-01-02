
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use super::tunnel_controls::{field_block, field_pair, BoolFn, Choice, EditFn, Input};

const ROOT: &str = "new-conn-ws-fields";

pub use super::tunnel_field_contracts::{
    is_ws_url_valid, TunnelFieldChoice, WebSocketTunnelFieldsValue as WebSocketValue, WsMode,
};

type ModeFn<S> = Rc<dyn Fn(&mut S, WsMode) + 'static>;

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
