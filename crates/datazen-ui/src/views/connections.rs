//! Connection list and native connection form.

use super::*;
use crate::state_def::ProbeState;
use crate::ui::prelude::*;

use crate::state_def::AppState;
use rune::tok::{self, type_};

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
    typography::secondary_label(theme, label.to_owned())
}

fn connection_text_field<'a>(
    key: &str,
    value: &'a rune::TextEdit,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
) -> TextField<'a> {
    TextField::standard(key.to_owned(), value)
        .height(36.0)
        .pad_x(12.0)
        .on_edit(edit)
        .on_change(|state: &mut AppState, _| state.invalidate_connection_probe())
}

fn section_toggle(key: &str, title: &str, subtitle: Option<&str>, theme: tok::Theme) -> El {
    let mut left = col()
        .flex_width()
        .gap(2.0)
        .child(typography::secondary_label(theme, title.to_owned()));
    left.push_some(subtitle, |sub| {
        typography::secondary_label(theme, sub.to_owned())
    });
    layout::full_row(key.to_owned())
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

/// File editors with an implicit catalog use the sidebar instead of a
/// second engine input. The modal and the form must choose the same layout.
pub(super) fn compact_file_form(state: &AppState) -> bool {
    let engine = state.connection_engine.text.trim();
    state.desktop.connection_uses_file_path(engine) && state.file_catalog(engine).is_some()
}

/// Connection form body (React-aligned grid/sections) with preserved keys for
/// tests and flows.
pub fn connection_form_fields(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    overlays: &mut Vec<El>,
) -> El {
    // The displayed value and its edit callback must address the same draft.
    macro_rules! input {
        ($key:literal, $field:ident) => {
            connection_text_field($key, &state.$field, |s| &mut s.$field)
        };
    }
    let saved_advanced = saved_advanced::view(state, dark, overlays);
    if compact_file_form(state) {
        let colors = crate::ui::theme::colors(dark);
        let field = |label: &str, input: TextField<'_>, placeholder: &str| {
            let control = input
                .height(40.0)
                .text_style(rune::TextStyle::new(13.0, 400.0).mono())
                .label(label.to_owned())
                .placeholder(placeholder.to_owned())
                .build(dark);
            col()
                .w_full()
                .gap(4.0)
                .child(styled_text(
                    format!("{label} *"),
                    typography::SMALL,
                    colors.fg_secondary,
                ))
                .child(control)
        };
        // The original file form has a real section caption before a 12pt
        // field stack. It uses the regular 40pt connection input for both
        // editable fields; no unsupported picker/Advanced actions are added.
        let caption = styled_text(
            t("newConn.connectionConfig").to_uppercase(),
            rune::TextStyle::new(11.0, 600.0).lh(16.5).tracking(0.55),
            colors.fg_muted,
        )
        .key("connection-sqlite-config-heading");
        let fields = layout::stack("connection-sqlite-field-stack", 12.0)
            .child(
                field(
                    t("newConn.connName"),
                    input!("connection-name-input", connection_name),
                    t("newConn.namePlaceholder"),
                )
                .key("connection-section-basic"),
            )
            .child(
                field(
                    t("newConn.dbFilePath"),
                    input!("connection-database-input", connection_database),
                    "/path/to/db.sqlite",
                )
                .key("connection-section-file"),
            );
        return connection_form_body(
            state,
            [caption, fields]
                .into_iter()
                .chain(clear_saved_password_checkbox(state, dark))
                .chain(saved_advanced),
        );
    }

    let field = |column: El, label: &str, input: TextField<'_>| {
        column
            .gap(6.0)
            .child(field_label(label, theme))
            .child(input.build(dark))
    };
    let fluid = || col().flex_width();
    let required = |label: &str| format!("{label} *");
    let name = field(
        fluid(),
        &required(t("newConn.connName")),
        input!("connection-name-input", connection_name),
    );
    let mut basic_fields = layout::full_row("connection-basic-fields")
        .gap(16.0)
        .child(name);
    let mut basic = layout::stack("connection-section-basic", 12.0);
    if state.connection_edit.is_some() {
        basic = basic.child(field_label(t("newConn.connectionConfig"), theme));
    } else {
        basic_fields = basic_fields.child(field(
            col().w(220.0),
            t("newConn.dbType"),
            input!("connection-engine-input", connection_engine),
        ));
    }
    let basic = basic.child(basic_fields);

    if state
        .desktop
        .connection_uses_file_path(state.connection_engine.text.trim())
    {
        let path = field(
            layout::full_column("connection-section-file"),
            &required(t("newConn.dbFilePath")),
            input!("connection-database-input", connection_database),
        );
        return connection_form_body(
            state,
            [basic, path]
                .into_iter()
                .chain(clear_saved_password_checkbox(state, dark))
                .chain(saved_advanced),
        );
    }

    let host = field(
        fluid(),
        &required(t("newConn.host")),
        input!("connection-address-input", connection_address),
    );
    let database = field(
        fluid(),
        t("newConn.database"),
        input!("connection-database-input", connection_database),
    );
    let mut connection = layout::stack("connection-section-connection", 12.0);
    let endpoint = layout::full_row("connection-connection-fields")
        .gap(16.0)
        .child(host);
    if state.connection_edit.is_some() {
        let port = field(
            fluid(),
            t("newConn.port"),
            input!("connection-port-input", connection_port),
        );
        connection = connection.child(endpoint.child(port)).child(database);
    } else {
        connection = connection.child(endpoint.child(database));
    }

    let row_user_pass = row()
        .w_full()
        .gap(16.0)
        .child(field(
            fluid(),
            t("newConn.username"),
            input!("connection-username-input", connection_username),
        ))
        .child(field(
            fluid(),
            t("newConn.password"),
            input!("connection-password-input", connection_password).secure(),
        ));
    let mut connection = connection.child(row_user_pass);
    connection.extend_children(clear_saved_password_checkbox(state, dark));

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
    let ssh = if state.desktop.supports_native_saved_ssh() {
        super::connection_ssh_preset::view(state, dark, overlays)
    } else {
        let ssh_label = if state.connection_ssh_enabled {
            t("newConn.nativeSshDraftTitle")
        } else {
            t("newConn.tunnel")
        };
        let ssh = layout::stack("connection-section-ssh", 10.0)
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
                        rune::icon(&crate::icons::ICON_CHEVRON_DOWN, 14.0)
                            .color(theme.text_secondary),
                    )
                    .child(
                        typography::secondary_label(theme, ssh_label)
                            .key("connection-section-ssh-title")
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
                            .child(typography::label(
                                theme,
                                if state.connection_ssh_enabled {
                                    t("newConn.nativeSshDraftEnabled")
                                } else {
                                    t("newConn.nativeSshDraftEnable")
                                },
                            ))
                            .on_press(|state: &mut AppState| {
                                state.invalidate_connection_probe();
                                state.connection_ssh_enabled = !state.connection_ssh_enabled;
                            }),
                    ),
            )
            .child(
                layout::stack("connection-ssh-fields", 12.0)
                    .px(12.0)
                    .py(12.0)
                    .radius(8.0)
                    .border(1.0, theme.card_border)
                    .fill(theme.bg)
                    .child(
                        row()
                            .w_full()
                            .gap(16.0)
                            .child(field(
                                fluid(),
                                t("newConn.sshHost"),
                                input!("connection-ssh-host-input", connection_ssh_host),
                            ))
                            .child(field(
                                col().w(120.0),
                                t("newConn.sshPort"),
                                input!("connection-ssh-port-input", connection_ssh_port),
                            ))
                            .child(field(
                                fluid(),
                                t("newConn.sshUsername"),
                                input!("connection-ssh-username-input", connection_ssh_username),
                            )),
                    ),
            );
        Some(ssh)
    };
    let redis_options = redis_form::view(state, theme, dark);
    connection_form_body(
        state,
        [basic, connection, redis_options, advanced]
            .into_iter()
            .chain(ssh),
    )
}

fn connection_form_body(state: &AppState, fields: impl IntoIterator<Item = El>) -> El {
    let error_text = state.connection_error.clone().unwrap_or_default();
    let error_row = layout::full_row("connection-form-error")
        .min_h(if state.connection_error.is_some() {
            20.0
        } else {
            0.0
        })
        .child(styled_text(error_text, type_::LABEL, palette::danger_text(false)).wrap());

    let fields = fields.into_iter().fold(
        layout::stack("connection-form-fields", 16.0),
        |body, field| body.child(field),
    );
    let mut form = layout::stack("connection-form", 16.0)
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
            if matches!(state.connection_probe, ProbeState::Finished(_))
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

    let result = match state.connection_probe {
        ProbeState::Idle => return None,
        ProbeState::Pending => return Some(t("newConn.testing")),
        ProbeState::Finished(result) => result,
    };
    Some(t(match result {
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
