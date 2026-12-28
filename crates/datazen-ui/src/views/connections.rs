//! The connections page's shell: the home body (`connections_home`), the
//! and connection form dialog (A2).

use super::*;

use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::field::TextField;
use rune::tok::{self, type_};
use rune::{col, row, text, El};

use crate::ui::palette;

#[path = "redis_connection_form.rs"]
mod redis_form;
#[path = "saved_connection_advanced.rs"]
mod saved_advanced;

/// The connections page: the home body. The connection form and the import
/// dialog float over it from the root modal layer (`views/modals.rs`).
pub fn connection_list(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    connections_home(state, theme, dark)
}

fn field_label(label: &str, theme: tok::Theme) -> El {
    text(label.to_owned())
        .font(type_::LABEL)
        .color(theme.text_secondary)
}

fn form_input(
    key: &str,
    value: &rune::TextEdit,
    theme: tok::Theme,
    dark: bool,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
) -> El {
    connection_text_field(key, value, theme, edit).build(dark)
}

fn connection_text_field<'a>(
    key: &str,
    value: &'a rune::TextEdit,
    theme: tok::Theme,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
) -> TextField<'a> {
    TextField::new(key.to_owned(), value)
        .height(36.0)
        .pad_x(12.0)
        .radius(8.0)
        .fill(theme.card)
        .border(1.0, theme.card_border)
        .on_edit(edit)
        .on_change(|state: &mut AppState, _| state.invalidate_connection_probe())
}

fn password_input(
    key: &str,
    value: &rune::TextEdit,
    theme: tok::Theme,
    dark: bool,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
) -> El {
    TextField::new(key.to_owned(), value)
        .height(36.0)
        .pad_x(12.0)
        .radius(8.0)
        .fill(theme.card)
        .border(1.0, theme.card_border)
        .secure()
        .on_edit(edit)
        .on_change(|state: &mut AppState, _| state.invalidate_connection_probe())
        .build(dark)
}

fn section_toggle(key: &str, title: &str, subtitle: Option<&str>, theme: tok::Theme) -> El {
    let mut left = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(title.to_owned())
            .font(type_::LABEL)
            .color(theme.text_secondary),
    );
    if let Some(sub) = subtitle {
        left = left.child(
            text(sub.to_owned())
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    row()
        .key(key.to_owned())
        .w_full()
        .h(40.0)
        .px(12.0)
        .center_y()
        .gap(8.0)
        .radius(8.0)
        .border(1.0, theme.card_border)
        .fill(theme.card)
        .child(rune::icon(&crate::icons::ICON_CHEVRON_DOWN, 14.0).color(theme.text_secondary))
        .child(left)
}

fn clear_saved_password_checkbox(state: &AppState, dark: bool) -> Option<El> {
    let edit = state.connection_edit.as_ref()?;
    Some(
        crate::ui::toggle::Checkbox::new(
            "connection-clear-stored-credentials",
            edit.options.clear_saved_password,
        )
        .label(t("newConn.nativeClearSavedPassword"))
        .description(t("newConn.nativeClearSavedPasswordHint"))
        .on_toggle(|state: &mut AppState| {
            if let Some(edit) = state.connection_edit.as_mut() {
                edit.options.clear_saved_password = !edit.options.clear_saved_password;
            }
        })
        .build(crate::ui::kit::kit(dark)),
    )
}

/// Connection form body (React-aligned grid/sections) with preserved keys for
/// tests and flows.
pub fn connection_form_fields(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    overlays: &mut Vec<El>,
) -> El {
    let saved_advanced = saved_advanced::view(state, dark, overlays);
    // In the original SQLite form, the sidebar is the engine picker and the
    // name and local path each occupy a full row. Do not offer an unrelated
    // editable engine input in this file form; other engines are unchanged.
    let engine = state.connection_engine.text.trim();
    if engine.eq_ignore_ascii_case("sqlite") && state.desktop.connection_uses_file_path(engine) {
        let colors = crate::ui::theme::colors(dark);
        let field = |label: &str, input: El| {
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(format!("{label} *"))
                        .font(rune::TextStyle::new(12.0, 400.0).lh(16.0))
                        .color(colors.fg_secondary),
                )
                .child(input)
        };
        // The original file form has a real section caption before a 12pt
        // field stack. It uses the regular 40pt connection input for both
        // editable fields; no unsupported picker/Advanced actions are added.
        let caption = text(t("newConn.connectionConfig").to_uppercase())
            .key("connection-sqlite-config-heading")
            .font(rune::TextStyle::new(11.0, 600.0).lh(16.5).tracking(0.55))
            .color(colors.fg_muted);
        let fields = col()
            .key("connection-sqlite-field-stack")
            .w_full()
            .gap(12.0)
            .child(
                field(
                    t("newConn.connName"),
                    connection_text_field(
                        "connection-name-input",
                        &state.connection_name,
                        theme,
                        |state| &mut state.connection_name,
                    )
                    .height(40.0)
                    .radius(9.0)
                    .text_style(rune::TextStyle::new(13.0, 400.0).mono())
                    .label(t("newConn.connName"))
                    .placeholder(t("newConn.namePlaceholder"))
                    .build(dark),
                )
                .key("connection-section-basic"),
            )
            .child(
                field(
                    t("newConn.dbFilePath"),
                    connection_text_field(
                        "connection-database-input",
                        &state.connection_database,
                        theme,
                        |state| &mut state.connection_database,
                    )
                    .height(40.0)
                    .radius(9.0)
                    .text_style(rune::TextStyle::new(13.0, 400.0).mono())
                    .label(t("newConn.dbFilePath"))
                    .placeholder("/path/to/db.sqlite")
                    .build(dark),
                )
                .key("connection-section-file"),
            );
        return connection_form_body(
            state,
            theme,
            [caption, fields]
                .into_iter()
                .chain(clear_saved_password_checkbox(state, dark))
                .chain(saved_advanced),
        );
    }

    let name = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(field_label(&format!("{} *", t("newConn.connName")), theme))
        .child(form_input(
            "connection-name-input",
            &state.connection_name,
            theme,
            dark,
            |state: &mut AppState| &mut state.connection_name,
        ));
    let mut basic_fields = row()
        .key("connection-basic-fields")
        .w_full()
        .gap(16.0)
        .child(name);
    let mut basic = col().key("connection-section-basic").w_full().gap(12.0);
    if state.connection_edit.is_some() {
        basic = basic.child(field_label(t("newConn.connectionConfig"), theme));
    } else {
        basic_fields = basic_fields.child(
            col()
                .w(220.0)
                .gap(6.0)
                .child(field_label(t("newConn.dbType"), theme))
                .child(form_input(
                    "connection-engine-input",
                    &state.connection_engine,
                    theme,
                    dark,
                    |state: &mut AppState| &mut state.connection_engine,
                )),
        );
    }
    let basic = basic.child(basic_fields);

    if state
        .desktop
        .connection_uses_file_path(state.connection_engine.text.trim())
    {
        let path = col()
            .key("connection-section-file")
            .w_full()
            .gap(6.0)
            .child(field_label(
                &format!("{} *", t("newConn.dbFilePath")),
                theme,
            ))
            .child(form_input(
                "connection-database-input",
                &state.connection_database,
                theme,
                dark,
                |state: &mut AppState| &mut state.connection_database,
            ));
        return connection_form_body(
            state,
            theme,
            [basic, path]
                .into_iter()
                .chain(clear_saved_password_checkbox(state, dark))
                .chain(saved_advanced),
        );
    }

    let host = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(field_label(&format!("{} *", t("newConn.host")), theme))
        .child(form_input(
            "connection-address-input",
            &state.connection_address,
            theme,
            dark,
            |state: &mut AppState| &mut state.connection_address,
        ));
    let database = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(field_label(t("newConn.database"), theme))
        .child(form_input(
            "connection-database-input",
            &state.connection_database,
            theme,
            dark,
            |state: &mut AppState| &mut state.connection_database,
        ));
    let mut connection = col()
        .key("connection-section-connection")
        .w_full()
        .gap(12.0);
    let endpoint = row()
        .key("connection-connection-fields")
        .w_full()
        .gap(16.0)
        .child(host);
    if state.connection_edit.is_some() {
        let port = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(field_label(t("newConn.port"), theme))
            .child(form_input(
                "connection-port-input",
                &state.connection_port,
                theme,
                dark,
                |state: &mut AppState| &mut state.connection_port,
            ));
        connection = connection.child(endpoint.child(port)).child(database);
    } else {
        connection = connection.child(endpoint.child(database));
    }

    let row_user_pass = row()
        .w_full()
        .gap(16.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(field_label(t("newConn.username"), theme))
                .child(form_input(
                    "connection-username-input",
                    &state.connection_username,
                    theme,
                    dark,
                    |state: &mut AppState| &mut state.connection_username,
                )),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(field_label(t("newConn.password"), theme))
                .child(password_input(
                    "connection-password-input",
                    &state.connection_password,
                    theme,
                    dark,
                    |state: &mut AppState| &mut state.connection_password,
                )),
        );

    let mut connection = connection.child(row_user_pass);
    if let Some(clear) = clear_saved_password_checkbox(state, dark) {
        connection = connection.child(clear);
    }

    // Advanced (React-like toggle header; content minimal as state supports).
    let advanced = saved_advanced.unwrap_or_else(|| {
        col().w_full().gap(10.0).child(section_toggle(
            "connection-advanced-toggle",
            t("newConn.advanced"),
            None,
            theme,
        ))
    });

    // Tunnel/SSH section (React tunnel toggle + panel style), preserving SSH keys.
    let ssh_label = if state.connection_ssh_enabled {
        t("newConn.nativeSshDraftTitle")
    } else {
        t("newConn.tunnel")
    };
    let ssh = col()
        .key("connection-section-ssh")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .h(40.0)
                .px(12.0)
                .center_y()
                .gap(8.0)
                .radius(8.0)
                .border(1.0, theme.card_border)
                .fill(theme.card)
                .child(
                    rune::icon(&crate::icons::ICON_CHEVRON_DOWN, 14.0).color(theme.text_secondary),
                )
                .child(
                    text(ssh_label)
                        .key("connection-section-ssh-title")
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .grow(1.0),
                )
                .child(
                    row()
                        .key("connection-ssh-toggle")
                        .h(28.0)
                        .px(10.0)
                        .center_y()
                        .radius(crate::ui::BUTTON_RADIUS)
                        .fill(theme.control_off)
                        .hover(theme.hover)
                        .child(
                            text(if state.connection_ssh_enabled {
                                t("newConn.nativeSshDraftEnabled")
                            } else {
                                t("newConn.nativeSshDraftEnable")
                            })
                            .font(type_::LABEL)
                            .color(theme.text),
                        )
                        .on_press(|state: &mut AppState| {
                            state.invalidate_connection_probe();
                            state.connection_ssh_enabled = !state.connection_ssh_enabled;
                        }),
                ),
        )
        .child(
            col()
                .key("connection-ssh-fields")
                .w_full()
                .gap(12.0)
                .px(12.0)
                .py(12.0)
                .radius(8.0)
                .border(1.0, theme.card_border)
                .fill(theme.bg)
                .child(
                    row()
                        .w_full()
                        .gap(16.0)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(6.0)
                                .child(field_label(t("newConn.sshHost"), theme))
                                .child(form_input(
                                    "connection-ssh-host-input",
                                    &state.connection_ssh_host,
                                    theme,
                                    dark,
                                    |state: &mut AppState| &mut state.connection_ssh_host,
                                )),
                        )
                        .child(
                            col()
                                .w(120.0)
                                .gap(6.0)
                                .child(field_label(t("newConn.sshPort"), theme))
                                .child(form_input(
                                    "connection-ssh-port-input",
                                    &state.connection_ssh_port,
                                    theme,
                                    dark,
                                    |state: &mut AppState| &mut state.connection_ssh_port,
                                )),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(6.0)
                                .child(field_label(t("newConn.sshUsername"), theme))
                                .child(form_input(
                                    "connection-ssh-username-input",
                                    &state.connection_ssh_username,
                                    theme,
                                    dark,
                                    |state: &mut AppState| &mut state.connection_ssh_username,
                                )),
                        ),
                ),
        );

    let ssh = if state.desktop.supports_native_saved_ssh() {
        super::connection_ssh_preset::view(state, dark, overlays)
    } else {
        Some(ssh)
    };
    let redis_options = redis_form::view(state, theme, dark);
    connection_form_body(
        state,
        theme,
        [basic, connection, redis_options, advanced]
            .into_iter()
            .chain(ssh),
    )
}

fn connection_form_body(
    state: &AppState,
    theme: tok::Theme,
    fields: impl IntoIterator<Item = El>,
) -> El {
    let error_text = state.connection_error.clone().unwrap_or_default();
    let error_row = row()
        .key("connection-form-error")
        .w_full()
        .min_h(if state.connection_error.is_some() {
            20.0
        } else {
            0.0
        })
        .child(
            text(error_text)
                .font(type_::LABEL)
                .color(palette::danger_text(false))
                .wrap(),
        );

    let fields = fields.into_iter().fold(
        col().key("connection-form-fields").w_full().gap(16.0),
        |body, field| body.child(field),
    );
    let mut form = col()
        .key("connection-form")
        .w_full()
        .gap(16.0)
        .child(fields)
        .child(error_row);
    if state.connection_edit.is_some() {
        form = form.on_drawn_layout_tx(|state: &mut AppState, _, tx| {
            let Some(edit) = state.connection_edit.as_mut() else {
                return;
            };
            if edit.revealed_error != state.connection_error {
                edit.revealed_error.clone_from(&state.connection_error);
                if edit.revealed_error.is_some() {
                    tx.scroll_into_view_in("connection-dialog-body", "connection-form-error");
                    return;
                }
            }
            if state.connection_probe_result.is_some()
                && edit.revealed_probe != Some(state.connection_probe_id)
            {
                edit.revealed_probe = Some(state.connection_probe_id);
                tx.scroll_into_view_in("connection-dialog-body", "connection-probe-status");
                return;
            }
            tx.live_only();
        });
    }
    if let Some(status) = connection_probe_status(state) {
        form.child(
            row()
                .key("connection-probe-status")
                .role("status")
                .w_full()
                .child(text(status).wrap()),
        )
    } else {
        form
    }
}

fn connection_probe_status(state: &AppState) -> Option<&'static str> {
    use datazen_ui_api::ConnectionProbeError as Error;

    if state.connection_probe_pending {
        return Some(t("newConn.testing"));
    }
    Some(t(match state.connection_probe_result? {
        Ok(()) => "newConn.nativeProbeConnected",
        Err(Error::MissingAddress) => "newConn.nativeProbeMissingAddress",
        Err(Error::InvalidAddress) => "newConn.nativeProbeInvalidAddress",
        Err(Error::Unavailable) => "newConn.nativeProbeUnavailable",
        Err(Error::TunnelUnavailable) => "newConn.nativeProbeTunnelUnavailable",
        Err(Error::CredentialsMustBeReentered) => "newConn.nativeProbeCredentialsChanged",
        Err(Error::AuthenticationFailed) => "newConn.nativeProbeAuthenticationFailed",
        Err(Error::CannotConnect) => "newConn.nativeProbeCannotConnect",
        Err(Error::TimedOut) => "newConn.nativeProbeTimedOut",
    }))
}
