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

use crate::ui::layout;
use std::rc::Rc;

use rune::{col, row, El, TextEdit};

use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::label::Label;
use crate::ui::select::Select;

const ROOT: &str = "new-conn-http-proxy-fields";

pub use super::tunnel_field_contracts::{
    HttpProxyScheme, HttpProxyTunnelFieldsValue as HttpProxyValue,
};

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type SchemeFn<S> = Rc<dyn Fn(&mut S, HttpProxyScheme) + 'static>;
type BoolFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut bool + 'static>;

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
            "host",
            "newConn.httpProxyHost",
            "proxy.corp.example",
            value.host.clone(),
            self.host.clone(),
            false,
            true,
            dark,
        );
        let port = field_block(
            "port",
            "newConn.httpProxyPort",
            "8080",
            value.port.clone(),
            self.port.clone(),
            false,
            true,
            dark,
        );
        root = root.child(field_pair(host, port));

        let labels = ["HTTP", "HTTPS"];
        let values = ["http", "https"];
        let mut scheme = Select::new("new-conn-http-proxy-scheme", &labels)
            .values(&values)
            .current(Some(value.scheme.label()))
            .label(t("newConn.httpProxyScheme"));
        if let Some(accessor) = self.scheme_open.clone() {
            let open = accessor.clone();
            scheme = scheme.open(value.scheme_open).on_toggle(move |s: &mut S| {
                *open(s) = true;
            });
            let open = accessor.clone();
            scheme = scheme.on_close(move |s: &mut S| *open(s) = false);
            if let Some(on_scheme) = self.on_scheme.clone() {
                let open = accessor.clone();
                scheme = scheme.on_choose(move |s: &mut S, chosen: &str, _tx: &mut rune::Tx| {
                    on_scheme(s, HttpProxyScheme::from_value(chosen));
                    *open(s) = false;
                });
            }
        } else {
            // The base requires a toggle for an enabled select; without a host
            // accessor it simply never opens rather than panicking in debug.
            scheme = scheme.on_toggle(|_s: &mut S| {});
        }
        let scheme = layout::stack("new-conn-http-proxy-scheme-block", 4.0)
            .child(
                Label::new(
                    "new-conn-http-proxy-scheme-label",
                    t("newConn.httpProxyScheme"),
                )
                .required(true)
                .build(dark),
            )
            .child(scheme.build(&k, layer).h(36.0));
        let timeout = field_block(
            "timeout",
            "newConn.httpProxyTimeout",
            "30",
            value.timeout.clone(),
            self.timeout.clone(),
            false,
            false,
            dark,
        );
        root = root.child(field_pair(scheme, timeout));

        let username = field_block(
            "username",
            "newConn.httpProxyUsername",
            "",
            value.username.clone(),
            self.username.clone(),
            false,
            false,
            dark,
        );
        let password = field_block(
            "password",
            "newConn.httpProxyPassword",
            "",
            value.password.clone(),
            self.password.clone(),
            true,
            false,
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

fn field_pair(left: El, right: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .child(col().grow(1.0).min_w(0.0).child(left))
        .child(col().grow(1.0).min_w(0.0).child(right))
}

fn field_block<S: 'static>(
    suffix: &str,
    label_key: &str,
    placeholder: &str,
    value: TextEdit,
    edit: EditFn<S>,
    secure: bool,
    required: bool,
    dark: bool,
) -> El {
    let k = kit(dark);
    let key = format!("new-conn-http-proxy-{suffix}");
    let mut field = TextField::new(key.clone(), &value)
        .height(40.0)
        .pad_x(10.0)
        .framed(k, k.radius.sm, k.c.surface_base)
        .placeholder(placeholder);
    if secure {
        field = field.secure();
    }
    field = field.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
    layout::stack(format!("{key}-block"), 4.0)
        .child(
            Label::new(format!("{key}-label"), t(label_key))
                .required(required)
                .build(dark),
        )
        .child(field.build(dark))
}
