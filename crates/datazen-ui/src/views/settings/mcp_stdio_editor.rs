use crate::{
    i18n::t,
    types::Section,
    ui::{field::TextField, kit::kit, label::Label},
    AppState,
};
use datazen_ui_api::{NativeMcpStdioEdit, NativeMcpStdioReview};
use rune::{col, row, text, El, TextEdit};
use rune_kit::{Button, ButtonVariant};

#[derive(Default)]
pub(crate) struct Editor {
    open: bool,
    review: Option<NativeMcpStdioReview>,
    id: TextEdit,
    name: TextEdit,
    command: TextEdit,
    failed_open: bool,
    failed_save: bool,
}

fn current(state: &AppState) -> bool {
    state.active == Section::Settings
        && state.settings_section() == "mcpClient"
        && state.desktop.supports_native_mcp_stdio_edit()
}

fn open(state: &mut AppState, id: Option<&str>) {
    if !current(state) || state.mcp_stdio_editor.open {
        return;
    }
    let mut form = Editor {
        open: true,
        ..Editor::default()
    };
    if let Some(id) = id {
        match state.desktop.review_native_mcp_stdio(id) {
            Ok(review) => {
                form.name = TextEdit::new(&review.name);
                form.review = Some(review);
            }
            Err(_) => form.failed_open = true,
        }
    }
    state.mcp_stdio_editor = form;
}

fn save(state: &mut AppState) {
    let form = &state.mcp_stdio_editor;
    if !current(state) || !form.open || form.failed_open {
        return;
    }
    let name = form.name.text.trim().to_owned();
    let edit = match &form.review {
        Some(review) => NativeMcpStdioEdit::Rename {
            reviewed: review.clone(),
            name,
        },
        None => NativeMcpStdioEdit::Create {
            id: form.id.text.trim().into(),
            name,
            command: form.command.text.trim().into(),
        },
    };
    if state.desktop.edit_native_mcp_stdio(edit).is_err() {
        state.mcp_stdio_editor.failed_save = true;
    } else {
        state.mcp_stdio_editor = Editor::default();
        state.native_mcp_inventory = Some(state.desktop.read_native_mcp_client_inventory());
    }
}

pub(super) fn add_button(dark: bool) -> El {
    row().child(
        Button::new(t("mcpClient.addServer"))
            .on_press(|s| open(s, None))
            .build(kit(dark))
            .key("mcp-stdio-add"),
    )
}

pub(super) fn edit_button(dark: bool, id: &str) -> El {
    let key = format!("mcp-stdio-edit-{id}");
    let id = id.to_owned();
    row().child(
        Button::new(t("mcpClient.edit"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s| open(s, Some(&id)))
            .build(kit(dark))
            .key(key),
    )
}

pub(super) fn view(state: &AppState, dark: bool) -> El {
    let form = &state.mcp_stdio_editor;
    let mut body = col().w_full().gap(8.0);
    if !form.open {
        return body;
    }
    body = body.key("mcp-stdio-editor");
    if form.failed_open {
        body = body.child(
            text(t("settings.nativeMcpStdioUnavailable"))
                .role("status")
                .wrap(),
        );
    } else {
        type EditField = fn(&mut AppState) -> &mut TextEdit;
        let fields: [(&str, &str, &TextEdit, EditField); 3] = [
            ("mcp-stdio-id", "ID", &form.id, |s| {
                &mut s.mcp_stdio_editor.id
            }),
            (
                "mcp-stdio-name",
                t("mcpClient.serverName"),
                &form.name,
                |s| &mut s.mcp_stdio_editor.name,
            ),
            (
                "mcp-stdio-command",
                t("mcpClient.command"),
                &form.command,
                |s| &mut s.mcp_stdio_editor.command,
            ),
        ];
        for (key, label, value, edit) in fields {
            if form.review.is_some() && key != "mcp-stdio-name" {
                continue;
            }
            body = body.child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        Label::new(format!("{key}-label"), label)
                            .required(true)
                            .build(dark),
                    )
                    .child(
                        TextField::new(key, value)
                            .label(label)
                            .on_edit(edit)
                            .build(dark),
                    ),
            );
        }
    }
    if form.failed_save {
        body = body.child(
            text(t("settings.nativeMcpStdioFailed"))
                .role("status")
                .wrap(),
        );
    }
    let mut footer = row().gap(8.0).child(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut AppState| s.mcp_stdio_editor = Editor::default())
            .build(kit(dark))
            .key("mcp-stdio-cancel"),
    );
    if !form.failed_open {
        footer = footer.child(
            Button::new(t("common.save"))
                .disabled(
                    form.name.text.trim().is_empty()
                        || (form.review.is_none()
                            && (form.id.text.trim().is_empty()
                                || form.command.text.trim().is_empty())),
                )
                .on_press(save)
                .build(kit(dark))
                .key("mcp-stdio-save"),
        );
    }
    body.child(footer)
}
