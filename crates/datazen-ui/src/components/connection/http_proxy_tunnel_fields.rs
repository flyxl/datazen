//! HTTP proxy tunnel fields, ported 1:1 from
//! `packages/frontend/src/components/connection/HttpProxyTunnelFields.tsx`.
//!
//! React renders six controlled inputs (host, port, scheme, timeout, username,
//! password) plus a localized hint. There is no local validation in that source:
//! the form owns validation errors, so no error key is invented here.
//!
//! ## Contract
//!
//! [`HttpProxyValue`] is `HttpProxyTunnelFieldsValue` re-exported from
//! `tunnel_field_contracts`, the single definition site. Existing callers keep
//! the old local name; remove the re-export when they import the contract
//! directly.
//!
//! ## Keys
//!
//! Root `new-conn-http-proxy-fields`; fields `new-conn-http-proxy-{host,port,
//! scheme,timeout,username,password}` (the React `data-testid`s) and a
//! `new-conn-http-proxy-hint` text node.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use super::tunnel_controls::{field_block, field_pair, BoolFn, Choice, EditFn, Input};

const ROOT: &str = "new-conn-http-proxy-fields";

pub use super::tunnel_field_contracts::{
    HttpProxyScheme, HttpProxyTunnelFieldsValue as HttpProxyValue, TunnelFieldChoice,
};

type SchemeFn<S> = Rc<dyn Fn(&mut S, HttpProxyScheme) + 'static>;

/// Builder for the field group. `S` owns the five text edits and handles the
/// scheme change; no IPC or network call happens here.
pub struct HttpProxyTunnelFields<'a, S: 'static> {
    value: &'a HttpProxyValue,
    host: EditFn<S>,
    port: EditFn<S>,
    username: EditFn<S>,
    password: EditFn<S>,
    timeout: EditFn<S>,
    scheme_open: Option<BoolFn<S>>,
    on_scheme: Option<SchemeFn<S>>,
}

impl<'a, S: 'static> HttpProxyTunnelFields<'a, S> {
    pub fn new(
        value: &'a HttpProxyValue,
        host: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        port: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        username: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        password: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        timeout: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            value,
            host: Rc::new(host),
            port: Rc::new(port),
            username: Rc::new(username),
            password: Rc::new(password),
            timeout: Rc::new(timeout),
            scheme_open: None,
            on_scheme: None,
        }
    }

    crate::ui::callbacks! {
        scheme_open<'b>(&'b mut S) -> &'b mut bool;
        on_scheme(&mut S, HttpProxyScheme);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let value = self.value;
        let mut root = layout::stack(ROOT, 12.0);

        let host = field_block(
            "new-conn-http-proxy-host",
            "newConn.httpProxyHost",
            "proxy.corp.example",
            &value.host,
            self.host,
            Input::Required,
            dark,
        );
        let port = field_block(
            "new-conn-http-proxy-port",
            "newConn.httpProxyPort",
            "8080",
            &value.port,
            self.port,
            Input::Required,
            dark,
        );
        root = root.child(field_pair(host, port));

        let scheme = Choice {
            key: "new-conn-http-proxy-scheme",
            label: "newConn.httpProxyScheme",
            required: true,
            options: HttpProxyScheme::ALL.map(|item| (item.value(), item.label())),
            current: value.scheme.value(),
            open: value.scheme_open,
            access: self.scheme_open,
            choose: self.on_scheme,
            decode: HttpProxyScheme::from_value,
        }
        .build(dark, layer);
        let timeout = field_block(
            "new-conn-http-proxy-timeout",
            "newConn.httpProxyTimeout",
            "30",
            &value.timeout,
            self.timeout,
            Input::Optional,
            dark,
        );
        root = root.child(field_pair(scheme, timeout));

        let username = field_block(
            "new-conn-http-proxy-username",
            "newConn.httpProxyUsername",
            "",
            &value.username,
            self.username,
            Input::Optional,
            dark,
        );
        let password = field_block(
            "new-conn-http-proxy-password",
            "newConn.httpProxyPassword",
            "",
            &value.password,
            self.password,
            Input::Secret,
            dark,
        );
        root = root.child(field_pair(username, password));
        root.child(
            crate::ui::typography::caption(k, t("newConn.httpProxyHint"))
                .key("new-conn-http-proxy-hint")
                .wrap(),
        )
    }
}
