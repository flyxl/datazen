//! Native saved tunnel editors, probes and reference review.
use crate::ui::prelude::*;
use datazen_ui_api::{
    BuiltinLanguage, HttpProxyScheme, HttpProxyTunnelConfig, NativeHttpProxyDefinition,
    NativeTunnelInspectionRow, NativeTunnelPassword, NativeTunnelReferenceStatus,
    NativeTunnelStoreError, SavedTunnelKind,
};
use rune::TextEdit;

use super::settings_ui::section_title;
use crate::{
    components::connection::http_proxy_tunnel_fields::{
        HttpProxyScheme as FieldScheme, HttpProxyTunnelFields, HttpProxyValue,
    },
    i18n::t,
    ui::{dialog::Dialog, field::TextField, kit::kit, label::Label},
    AppState,
};

/// The kind label's i18n key.
fn tunnel_kind_label_key(kind: SavedTunnelKind) -> &'static str {
    match kind {
        SavedTunnelKind::Ssh => "settings.tunnels.kind.ssh",
        SavedTunnelKind::HttpProxy => "settings.tunnels.kind.httpProxy",
        SavedTunnelKind::WebSocket => "settings.tunnels.kind.websocket",
    }
}

#[path = "tunnels_delete.rs"]
mod deletion;
#[path = "tunnels_probe.rs"]
mod probe;
#[path = "tunnels_ssh.rs"]
mod ssh_editor;
#[path = "tunnels_websocket.rs"]
mod websocket_editor;

const KEY: &str = "tunnel-edit-dialog";

#[derive(Default)]
pub(crate) struct NativeTunnels {
    rows: Vec<NativeTunnelInspectionRow>,
    inspection: Option<(String, NativeTunnelReferenceStatus)>,
    loaded: bool,
    list_error: bool,
    copy_failed: bool,
    epoch: u64,
    editor: Option<SavedTunnelKind>,
    form: HttpProxyEditor,
    ssh: ssh_editor::Editor,
    websocket: websocket_editor::Editor,
    deletion: Option<deletion::Request>,
    probe: probe::Probe,
}

impl NativeTunnels {
    fn modal_open(&self) -> bool {
        self.editor.is_some() || self.deletion.is_some() || self.probe.dialog.open
    }
}

#[derive(Default)]
struct HttpProxyEditor {
    id: Option<String>,
    name: TextEdit,
    value: HttpProxyValue,
    password_configured: bool,
    remove_password: bool,
    save_error: Option<NativeTunnelStoreError>,
}

impl HttpProxyEditor {
    fn from_saved(saved: NativeHttpProxyDefinition) -> Self {
        let proxy = saved.proxy;
        Self {
            id: Some(saved.id),
            name: TextEdit::new(saved.name),
            value: HttpProxyValue {
                host: TextEdit::new(proxy.host),
                port: TextEdit::new(proxy.port.to_string()),
                scheme: FieldScheme::from_value(proxy.scheme.as_str()),
                username: TextEdit::new(proxy.username.unwrap_or_default()),
                timeout: TextEdit::new(
                    proxy
                        .connect_timeout_secs
                        .map(|secs| secs.to_string())
                        .unwrap_or_default(),
                ),
                ..HttpProxyValue::default()
            },
            password_configured: saved.password_configured,
            ..Self::default()
        }
    }

    fn validation_message(&self) -> Option<&'static str> {
        let fields = &self.value;
        if self.name.text.trim().is_empty() {
            Some("settings.tunnels.validation.name")
        } else if fields.host.text.trim().is_empty() {
            Some("settings.tunnels.validation.httpProxyHost")
        } else if fields
            .port
            .text
            .trim()
            .parse::<u16>()
            .map_or(true, |port| port == 0)
        {
            Some("settings.tunnels.validation.httpProxyPort")
        } else if !fields.timeout.text.trim().is_empty()
            && fields
                .timeout
                .text
                .trim()
                .parse::<u32>()
                .map_or(true, |timeout| timeout == 0)
        {
            Some("settings.nativeTunnels.timeout")
        } else {
            None
        }
    }

    fn proxy(&self) -> Option<HttpProxyTunnelConfig> {
        let host = self.value.host.text.trim();
        let username = self.value.username.text.trim();
        let port: u16 = self.value.port.text.trim().parse().ok()?;
        let timeout = self.value.timeout.text.trim();
        let timeout: Option<u32> = if timeout.is_empty() {
            None
        } else {
            Some(timeout.parse().ok()?)
        };
        if self.name.text.trim().is_empty() || host.is_empty() || port == 0 || timeout == Some(0) {
            return None;
        }
        Some(HttpProxyTunnelConfig {
            enabled: true,
            host: host.to_owned(),
            port,
            scheme: match self.value.scheme {
                FieldScheme::Http => HttpProxyScheme::Http,
                FieldScheme::Https => HttpProxyScheme::Https,
            },
            username: (!username.is_empty()).then(|| username.to_owned()),
            password: None,
            headers: None,
            connect_timeout_secs: timeout,
        })
    }
}

impl AppState {
    pub(crate) fn refresh_native_tunnels(&mut self) {
        if !self.desktop.supports_native_saved_tunnels() {
            return;
        }
        self.native_tunnels.inspection = None;
        self.native_tunnels.copy_failed = false;
        match self.desktop.native_tunnel_inspection_rows() {
            Ok(rows) => {
                self.native_tunnels.rows = rows;
                self.native_tunnels.loaded = true;
                self.native_tunnels.list_error = false;
            }
            Err(_) => {
                self.native_tunnels.rows.clear();
                self.native_tunnels.loaded = false;
                self.native_tunnels.list_error = true;
            }
        }
    }

    pub(crate) fn retire_native_tunnel_editor(&mut self) {
        // Drop in-memory authentication input on dismiss/change of route.
        self.native_tunnels.inspection = None;
        self.native_tunnels
            .form
            .value
            .password
            .replace_text(String::new());
        self.native_tunnels.editor = None;
        self.native_tunnels.form = HttpProxyEditor::default();
        self.native_tunnels.ssh = ssh_editor::Editor::default();
        self.native_tunnels.websocket = websocket_editor::Editor::default();
        self.native_tunnels.deletion = None;
        self.native_tunnels.probe = probe::Probe::default();
    }
}

fn is_current(state: &AppState) -> bool {
    state.in_settings_section("tunnels") && state.desktop.supports_native_saved_tunnels()
}

// Re-resolve the ticket on activation: a refresh may have retired the row.
fn available_row<'a>(state: &'a AppState, ticket: &str) -> Option<&'a NativeTunnelInspectionRow> {
    let info = &state.native_tunnels;
    if !is_current(state) || !info.loaded || info.modal_open() {
        return None;
    }
    info.rows
        .iter()
        .find(|row| row.ticket.as_deref() == Some(ticket))
}

fn inspect(state: &mut AppState, ticket: &str) {
    if available_row(state, ticket).is_none() {
        return;
    }
    let result = state.desktop.inspect_native_tunnel_references(ticket);
    state.native_tunnels.inspection = Some((ticket.into(), result));
}

fn inspection_copy(language: BuiltinLanguage, status: NativeTunnelReferenceStatus) -> &'static str {
    use NativeTunnelReferenceStatus::*;
    match (language, status) {
        (BuiltinLanguage::English, Referenced) => "Referenced by saved Native connections.",
        (BuiltinLanguage::English, NoneFound) => "None found in Native saved connections.",
        (BuiltinLanguage::English, Unverified) => {
            "Saved Native connection references could not be verified."
        }
        (BuiltinLanguage::SimplifiedChinese, Referenced) => "有 Native 已保存连接引用此隧道。",
        (BuiltinLanguage::SimplifiedChinese, NoneFound) => "未在 Native 已保存的连接中找到引用。",
        (BuiltinLanguage::SimplifiedChinese, Unverified) => "无法核实 Native 已保存连接中的引用。",
    }
}

fn editor_prefix(state: &AppState, kind: SavedTunnelKind) -> Option<&'static str> {
    match kind {
        SavedTunnelKind::HttpProxy => Some("tunnel"),
        SavedTunnelKind::Ssh if state.desktop.supports_native_saved_ssh() => Some("tunnel-ssh"),
        SavedTunnelKind::WebSocket if state.desktop.supports_native_tunnel_probe() => {
            Some("tunnel-websocket")
        }
        _ => None,
    }
}

fn open(state: &mut AppState, kind: SavedTunnelKind, id: Option<&str>) {
    let info = &state.native_tunnels;
    if !is_current(state)
        || !info.loaded
        || info.modal_open()
        || editor_prefix(state, kind).is_none()
    {
        return;
    }
    let Some(epoch) = info.epoch.checked_add(1) else {
        return;
    };
    match kind {
        SavedTunnelKind::Ssh => state.native_tunnels.ssh = ssh_editor::load(state, id),
        SavedTunnelKind::WebSocket => {
            state.native_tunnels.websocket = websocket_editor::load(state, id)
        }
        SavedTunnelKind::HttpProxy => {
            state.native_tunnels.form = match id {
                None => HttpProxyEditor::default(),
                Some(id) => match state.desktop.native_http_proxy_definition(id) {
                    Ok(record) => HttpProxyEditor::from_saved(record),
                    Err(_) => {
                        state.refresh_native_tunnels();
                        state.native_tunnels.list_error = true;
                        return;
                    }
                },
            };
        }
    }
    state.native_tunnels.epoch = epoch;
    state.native_tunnels.editor = Some(kind);
}

// Every opening gets a new epoch, including transitions between editor kinds.
fn owns_draft(state: &AppState, epoch: u64) -> bool {
    let info = &state.native_tunnels;
    is_current(state) && info.editor.is_some() && info.epoch == epoch
}

fn dismiss(state: &mut AppState, epoch: u64) {
    if owns_draft(state, epoch) {
        state.retire_native_tunnel_editor();
    }
}

fn editor_footer(
    k: &Kit,
    prefix: &str,
    epoch: u64,
    save: Option<Button>,
    submit: impl Fn(&mut AppState, &mut rune::Tx) + Clone + 'static,
) -> El {
    let mut footer = row().gap(8.0).justify_end().child(button::activated(
        button::regular(t("common.cancel"), ButtonVariant::Outline),
        k,
        format!("{prefix}-cancel"),
        move |s, _| dismiss(s, epoch),
    ));
    if let Some(save) = save {
        footer = footer.child(button::activated(save, k, format!("{prefix}-save"), submit));
    }
    footer
}

fn save(state: &mut AppState, epoch: u64) {
    if !owns_draft(state, epoch) {
        return;
    }
    let form = &state.native_tunnels.form;
    let Some(proxy) = form.proxy() else { return };
    let password = if !form.value.password.text.is_empty() {
        NativeTunnelPassword::Replace(form.value.password.text.clone())
    } else if form.remove_password {
        NativeTunnelPassword::Clear
    } else {
        NativeTunnelPassword::Keep
    };
    match state.desktop.save_native_http_proxy_definition(
        form.id.as_deref(),
        &form.name.text,
        proxy,
        password,
    ) {
        Ok(_saved) => {
            state.retire_native_tunnel_editor();
            state.refresh_native_tunnels();
        }
        Err(error) => state.native_tunnels.form.save_error = Some(error),
    }
}

fn dialog(state: &AppState, dark: bool, k: &Kit, layer: &mut Vec<El>) {
    let form = &state.native_tunnels.form;
    let epoch = state.native_tunnels.epoch;
    let mut field_overlays = Vec::new();
    let fields = HttpProxyTunnelFields::new(
        &form.value,
        |s: &mut AppState| &mut s.native_tunnels.form.value.host,
        |s: &mut AppState| &mut s.native_tunnels.form.value.port,
        |s: &mut AppState| &mut s.native_tunnels.form.value.username,
        |s: &mut AppState| &mut s.native_tunnels.form.value.password,
        |s: &mut AppState| &mut s.native_tunnels.form.value.timeout,
    )
    .scheme_open(|s| &mut s.native_tunnels.form.value.scheme_open)
    .on_scheme(|s, value| s.native_tunnels.form.value.scheme = value)
    .build(dark, &mut field_overlays);
    let title = if form.id.is_some() {
        "settings.tunnels.editor.editTitle"
    } else {
        "settings.tunnels.editor.createTitle"
    };
    let name_label = t("settings.tunnels.editor.name");
    let name = col()
        .key("tunnel-edit-name-block")
        .gap(4.0)
        .child(
            Label::new("tunnel-edit-name-label", name_label)
                .required(true)
                .build(dark),
        )
        .child(
            TextField::standard("tunnel-edit-name", &form.name)
                .height(32.0)
                .label(name_label)
                .placeholder(t("settings.tunnels.editor.namePlaceholder"))
                .on_edit::<AppState>(rune::edit_access(|s: &mut AppState| {
                    &mut s.native_tunnels.form.name
                }))
                .build(dark),
        );
    // Only HTTP proxy definitions are editable here. Show the fixed value
    // as text, never an unavailable kind picker or a faux form control.
    let kind = col()
        .key("tunnel-edit-kind-block")
        .gap(4.0)
        .child(Label::new("tunnel-edit-kind-label", t("settings.tunnels.editor.kind")).build(dark))
        .child(
            row().w_full().h(32.0).center_y().child(
                k.base_text(
                    t(tunnel_kind_label_key(SavedTunnelKind::HttpProxy)),
                    crate::ui::typography::BODY,
                )
                .key("tunnel-edit-kind-readable"),
            ),
        );

    // The original grid uses the viewport's md (768px) breakpoint. Track
    // just that threshold on the full-window dialog layer; its settled
    // width is independent of the form height or scroll position.
    let wide = rune::memo::layout_with("tunnel-edit-dialog-layer", |rect| rect[2] >= 768.0)
        .unwrap_or(false);
    let identity = if wide {
        row()
            .items_start()
            .child(name.flex_width())
            .child(kind.flex_width())
    } else {
        col().child(name.w_full()).child(kind.w_full())
    };
    let mut body = layout::stack("tunnel-edit-content", 12.0)
        .child(identity.key("tunnel-edit-identity").w_full().gap(12.0))
        .child(fields);
    if form.password_configured {
        let (hint, action) = if form.remove_password {
            (
                "settings.nativeTunnels.clearingPassword",
                "settings.nativeTunnels.keepPassword",
            )
        } else {
            (
                "settings.nativeTunnels.savedPassword",
                "settings.nativeTunnels.clearPassword",
            )
        };
        body = body
            .child(
                k.muted_text(t(hint), k.ty.text_xsmall)
                    .key("tunnel-password-state")
                    .wrap(),
            )
            .child(
                row().child(
                    button::small(t(action), ButtonVariant::Outline)
                        .on_press(|s: &mut AppState| {
                            let form = &mut s.native_tunnels.form;
                            form.remove_password = !form.remove_password;
                            if form.remove_password {
                                form.value.password.replace_text(String::new());
                            }
                        })
                        .build_keyed(k, "tunnel-clear-password"),
                ),
            );
    }
    if !form.name.text.is_empty()
        || !form.value.host.text.is_empty()
        || form.value.port.text != "8080"
    {
        body.push_some(form.validation_message(), |message| {
            k.muted_text(t(message), k.ty.text_xsmall)
                .key("tunnel-edit-validation")
                .role("status")
                .wrap()
        });
    }
    if let Some(error) = form.save_error {
        let key = match error {
            NativeTunnelStoreError::Credential => "settings.nativeTunnels.keyUnavailable",
            _ => "settings.tunnels.editor.saveFailed",
        };
        body = body.child(
            k.error_text(t(key), k.ty.text_xsmall)
                .key("tunnel-edit-error")
                .role("status")
                .wrap(),
        );
    }

    Dialog::new(KEY, t(title))
        .open_at(epoch)
        .width(540.0)
        .fill_height()
        .max_height(680.0)
        .description(t("settings.tunnels.editor.description"))
        .on_close(move |s| dismiss(s, epoch))
        .child(body)
        .footer(
            row()
                .gap(8.0)
                .justify_end()
                .child(
                    button::small(t("common.cancel"), ButtonVariant::Outline)
                        .on_press(move |s: &mut _| dismiss(s, epoch))
                        .build_keyed(k, "tunnel-edit-cancel"),
                )
                .child(
                    Button::new(t("common.save"))
                        .control_size(ControlSize::Small)
                        .disabled(form.proxy().is_none())
                        .on_press(move |s: &mut _| save(s, epoch))
                        .build_keyed(k, "tunnel-edit-save"),
                ),
        )
        .build(k, layer);
    layer.extend(field_overlays);
}

fn copy(state: &mut AppState, ticket: &str) {
    if available_row(state, ticket).is_none() {
        return;
    }
    let suffix = crate::i18n::with_language(state.builtin_language(), || {
        t("settings.tunnels.copySuffix")
    });
    match state.desktop.copy_native_tunnel(ticket, suffix) {
        Ok(_) => state.refresh_native_tunnels(),
        Err(_) => state.native_tunnels.copy_failed = true,
    }
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let k = kit(dark);
    let info = &state.native_tunnels;
    let mut heading = row()
        .w_full()
        .flex_wrap()
        .gap(16.0)
        .justify_between()
        .items_start()
        .child(
            section_title(
                k,
                layer,
                "tunnels-title".to_owned(),
                t("settings.tunnels.title"),
                Some(t("settings.tunnels.description")),
            )
            .flex_width(),
        );
    if info.loaded && !info.list_error {
        for (kind, label) in [
            (SavedTunnelKind::HttpProxy, "settings.tunnels.create"),
            (SavedTunnelKind::Ssh, "settings.nativeTunnels.createSsh"),
            (
                SavedTunnelKind::WebSocket,
                "settings.nativeTunnels.createWebSocket",
            ),
        ] {
            if let Some(prefix) = editor_prefix(state, kind) {
                let create = button::small(t(label), ButtonVariant::Outline)
                    .on_press(move |s: &mut _| open(s, kind, None))
                    .build_keyed(k, format!("{prefix}-create"));
                heading = heading.child(if kind == SavedTunnelKind::HttpProxy {
                    create.h(28.0).px(9.0)
                } else {
                    create
                });
            }
        }
    }
    let scope_key = if state.desktop.supports_native_saved_ssh() {
        "settings.nativeTunnels.sshScope"
    } else {
        "settings.nativeTunnels.scope"
    };
    let scope = k
        .faint_text(t(scope_key), crate::ui::typography::SMALL)
        .key("tunnel-supported-scope")
        .wrap();
    let mut panel = layout::stack("settings-tunnels-section", 16.0).child(heading);
    panel.push_if(info.copy_failed, || {
        text(t("settings.tunnels.copyFailed"))
            .key("tunnel-copy-error")
            .role("status")
            .wrap()
            .color(k.c.danger.fg)
    });
    if info.list_error {
        panel = panel
            .child(
                layout::aligned_row("tunnel-load-error", 8.0)
                    .child(
                        k.error_text(t("settings.nativeTunnels.loadFailed"), k.ty.text_xsmall)
                            .role("status")
                            .wrap()
                            .grow(1.0),
                    )
                    .child(
                        button::small(t("common.retry"), ButtonVariant::Ghost)
                            .on_press(AppState::refresh_native_tunnels)
                            .build_keyed(k, "tunnel-retry"),
                    ),
            )
            .child(scope);
    } else if info.loaded && info.rows.is_empty() {
        panel = panel.child(
            layout::stack("tunnel-list-empty", 8.0)
                .padding(17.0)
                .radius(6.0)
                .border(1.0, k.c.border_muted)
                .child(k.base_text(t("settings.tunnels.empty"), crate::ui::typography::BODY))
                .child(scope),
        );
    } else if info.loaded {
        let mut list = layout::stack("tunnel-list", 8.0);
        for inspection_row in &info.rows {
            let summary = &inspection_row.summary;
            let id = summary.id.clone();
            let mut item = layout::full_row(format!("tunnel-row-{}", id))
                .flex_wrap()
                .gap(12.0)
                .center_y()
                .px(13.0)
                .py(9.0)
                .framed(k, 6.0, k.c.surface_base)
                .child(
                    col()
                        .gap(2.0)
                        .flex_width()
                        .child(
                            k.base_text(summary.name.clone(), crate::ui::typography::BODY)
                                .key(format!("tunnel-row-{}-name", id)),
                        )
                        .child(
                            row().child(
                                row()
                                    .px(6.0)
                                    .py(2.0)
                                    .radius(4.0)
                                    .fill(k.alpha(k.c.text_accent, 0.2))
                                    .child(
                                        k.accent_text(
                                            t(tunnel_kind_label_key(summary.kind)),
                                            TextStyle::new(11.0, 400.0).lh(16.5),
                                        )
                                        .key(format!("tunnel-row-{}-kind", id)),
                                    ),
                            ),
                        ),
                );
            let language = state.builtin_language();
            let current = inspection_row.ticket.as_deref().and_then(|ticket| {
                info.inspection
                    .as_ref()
                    .filter(|(selected, _)| selected.as_str() == ticket)
                    .map(|(_, status)| *status)
            });
            if let Some(ticket) = inspection_row.ticket.clone() {
                let action = match language {
                    BuiltinLanguage::English => "Check references",
                    BuiltinLanguage::SimplifiedChinese => "检查引用",
                };
                item = item.child(
                    button::small(action, ButtonVariant::Ghost)
                        .on_press(move |s: &mut AppState| inspect(s, &ticket))
                        .build_keyed(k, format!("tunnel-inspect-{}", id)),
                );
            }
            let kind = summary.kind;
            if let Some(prefix) = editor_prefix(state, kind) {
                let edit_id = id.clone();
                item = item.child(
                    button::small(t("settings.tunnels.edit"), ButtonVariant::Ghost)
                        .on_press(move |s: &mut _| open(s, kind, Some(&edit_id)))
                        .build_keyed(k, format!("{prefix}-edit-{id}")),
                );
            }
            if let Some(ticket) = &inspection_row.ticket {
                let action = |label, key, run: fn(&mut AppState, &str)| {
                    let ticket = ticket.clone();
                    button::activated(
                        button::small(t(label), ButtonVariant::Ghost),
                        k,
                        key,
                        move |s, _| run(s, &ticket),
                    )
                };
                item.push_if(state.desktop.supports_native_tunnel_copy(), || {
                    action("settings.tunnels.copy", format!("tunnel-copy-{id}"), copy)
                });
                item.push_if(state.desktop.supports_native_tunnel_probe(), || {
                    let kind = match summary.kind {
                        SavedTunnelKind::Ssh => "ssh",
                        SavedTunnelKind::HttpProxy => "http-proxy",
                        SavedTunnelKind::WebSocket => "websocket",
                    };
                    action(
                        "settings.tunnels.test",
                        format!("tunnel-{kind}-test-{id}"),
                        probe::open,
                    )
                });
                item.push_if(state.desktop.supports_native_tunnel_delete(), || {
                    action(
                        "common.delete",
                        format!("tunnel-delete-{id}"),
                        deletion::open,
                    )
                });
            }
            let mut entry = col().fit_width().child(item);
            if let Some(status) = current {
                entry = entry.child(
                    k.muted_text(inspection_copy(language, status), k.ty.text_xsmall)
                        .key("tunnel-inspection-status")
                        .role("status")
                        .wrap(),
                );
                let scope = match language {
                    BuiltinLanguage::English => {
                        "This checks saved Native connections at that moment; it does not establish that deletion is safe."
                    }
                    BuiltinLanguage::SimplifiedChinese => {
                        "仅反映检查当时 Native 已保存的连接，不代表可以安全删除。"
                    }
                };
                entry = entry.child(
                    crate::ui::typography::caption(k, scope)
                        .key("tunnel-inspection-scope")
                        .wrap(),
                );
            }
            list = list.child(entry);
        }
        panel = panel.child(list).child(scope);
    }
    // Settings content scrolls; the bounded dialog and its dropdowns belong
    // to the shared window overlay, not to this short section panel.
    match info.editor {
        Some(SavedTunnelKind::Ssh) => ssh_editor::dialog(state, dark, k, layer),
        Some(SavedTunnelKind::WebSocket) => websocket_editor::dialog(state, dark, k, layer),
        Some(SavedTunnelKind::HttpProxy) => dialog(state, dark, k, layer),
        None => {}
    }
    deletion::dialog(state, k, layer);
    probe::dialog(state, dark, k, layer);
    layout::full_column("settings-section-tunnels").child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_saved_proxy_preserves_optional_timeout() {
        for timeout in [None, Some(30), Some(120)] {
            let saved = NativeHttpProxyDefinition {
                id: "fixture".into(),
                name: "Local proxy".into(),
                password_configured: false,
                proxy: HttpProxyTunnelConfig {
                    enabled: true,
                    host: "localhost".into(),
                    port: 3128,
                    scheme: HttpProxyScheme::Http,
                    username: None,
                    password: None,
                    headers: None,
                    connect_timeout_secs: timeout,
                },
            };
            let form = HttpProxyEditor::from_saved(saved);
            assert_eq!(form.proxy().unwrap().connect_timeout_secs, timeout);
        }
    }
}
