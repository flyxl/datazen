

use crate::ui::field::FieldFrame;
use crate::views::settings::settings_ui::plain_title;
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{text_input, TextEdit};
use rune_kit::State;

use super::mcp_client_section_state::{McpClientSectionState, McpClientStatus, McpServerConfigVm};
use crate::icons::{ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_TRASH};
use crate::ui::path_input::PathInput;
use crate::ui::toggle::Switch;
use crate::views::settings::setting_hint::SettingHint;
use crate::views::settings::settings_ui::{
    plain_row, section_title, toggle_row, ToggleRow as ToggleRowSpec,
};


pub struct McpClientSection<'a, S: 'static> {
    state: &'a McpClientSectionState,
    dark: bool,
    id_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    name_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    command_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    args_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    env_key_edit: Rc<dyn for<'x> Fn(&'x mut S, usize) -> &'x mut TextEdit>,
    env_value_edit: Rc<dyn for<'x> Fn(&'x mut S, usize) -> &'x mut TextEdit>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for McpClientSection<'_, S> {
        on_connect(&mut S, String);
        on_disconnect(&mut S, String);
        on_toggle_enabled(&mut S, String, bool);
        on_draft_enabled(&mut S, bool);
        on_draft_enabled_for_ai(&mut S, bool);
        on_edit(&mut S, String);
        on_delete(&mut S, String);
        on_add_server(&mut S);
        on_save(&mut S);
        on_cancel(&mut S);
        on_add_env(&mut S);
        on_remove_env(&mut S, usize);
        on_browse_command(&mut S);
        on_clear_mcp_error(&mut S);
        on_clear_server_error(&mut S, String);
        on_toggle_tools(&mut S, String);
    }
}

impl<'a, S: 'static> McpClientSection<'a, S> {
    pub fn new(
        state: &'a McpClientSectionState,
        dark: bool,
        id_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        name_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        command_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        args_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
        env_key_edit: Rc<dyn for<'x> Fn(&'x mut S, usize) -> &'x mut TextEdit>,
        env_value_edit: Rc<dyn for<'x> Fn(&'x mut S, usize) -> &'x mut TextEdit>,
    ) -> Self {
        Self {
            state,
            dark,
            id_edit: Rc::new(id_edit),
            name_edit: Rc::new(name_edit),
            command_edit: Rc::new(command_edit),
            args_edit: Rc::new(args_edit),
            env_key_edit,
            env_value_edit,
            callbacks: Default::default(),
        }
    }

    pub fn build(self, layer: &mut Vec<El>) -> El {
        let dark = self.dark;
        let k = kit(dark);
        let state = self.state;

        let mut body = layout::stack("mcp-client-section", 16.0);

        body = body.child(section_title(
            &k,
            layer,
            "mcp-client-title".to_owned(),
            t("mcpClient.title"),
            Some(t("mcpClient.description")),
        ));

        body.push_some(state.mcp_error.as_ref(), |message| {
            danger_strip::<S>(
                &k,
                "mcp-client-error".to_owned(),
                message,
                t("common.close"),
                self.callbacks.on_clear_mcp_error.clone(),
            )
        });

        body = body.child(col().key("mcp-saved-configs").child(plain_title(
            &k,
            "mcp-saved-configs-title",
            t("mcpClient.savedConfigs"),
        )));

        body.push_if(state.saved_configs.is_empty() && !state.show_form, || {
            k.muted_text(t("mcpClient.noSavedConfigs"), TextStyle::new(12.0, 400.0))
                .key("mcp-client-inventory-empty")
        });

        if !state.saved_configs.is_empty() {
            let mut list = layout::stack("mcp-saved-config-list", 4.0);
            for config in &state.saved_configs {
                list = list.child(self.saved_config_row(&k, layer, config));
            }
            body = body.child(list);
        }

        body = body.child(if state.show_form {
            self.build_form(&k, layer)
        } else {
            self.add_server_button(&k)
        });

        body = body.child(plain_title(
            &k,
            "mcp-runtime-title",
            t("mcpClient.runtimeStatus"),
        ));

        if state.mcp_servers.is_empty() {
            body = body.child(k.muted_text(t("mcpClient.noServers"), TextStyle::new(12.0, 400.0)));
        } else {
            let mut list = layout::stack("mcp-runtime-servers", 4.0);
            for server in &state.mcp_servers {
                list = list.child(self.runtime_server_row(&k, layer, server));
            }
            body = body.child(list);
        }

        body
    }

    fn saved_config_row(&self, k: &Kit, _layer: &mut Vec<El>, config: &McpServerConfigVm) -> El {
        let state = self.state;
        let server_error = state.server_error(&config.id);
        let is_connected = state.is_connected(&config.id);

        let mut card = layout::full_column(format!("mcp-saved-config-{}", config.id))
            .px(8.0)
            .py(8.0)
            .gap(6.0)
            .framed(k, k.radius.md, k.c.surface_base);

        let mut head = layout::aligned_row(format!("mcp-saved-config-head-{}", config.id), 8.0);

        let mut meta =
            layout::split_column(format!("mcp-saved-config-meta-{}", config.id)).gap(2.0);
        let mut name_row =
            layout::control_group(format!("mcp-saved-config-name-{}", config.id), 8.0);
        name_row = name_row.child(k.base_text(config.name.clone(), TextStyle::new(14.0, 400.0)));
        if server_error.is_some() {
            name_row = name_row.child(
                col()
                    .key(format!("mcp-config-failed-{}", config.id))
                    .px(6.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(k.alpha(k.c.danger.fg, 0.15))
                    .child(k.error_text(t("mcpClient.connectFailed"), TextStyle::new(10.0, 500.0))),
            );
        }
        meta = meta.child(name_row);
        meta = meta.child(k.muted_text(config.id.clone(), TextStyle::new(12.0, 400.0)));
        head = head.child(meta);

        let mut switch = Switch::new(format!("mcp-config-switch-{}", config.id), config.enabled)
            .label(t("mcpClient.enabled"))
            .hide_label();
        if let Some(f) = &self.callbacks.on_toggle_enabled {
            let f = Rc::clone(f);
            let id = config.id.clone();
            let next = !config.enabled;
            switch = switch.on_toggle(move |s: &mut S| f(s, id.clone(), next));
        }
        head = head.child(switch.build(k));

        if !is_connected && config.enabled {
            let label = if server_error.is_some() {
                if state.is_connecting(&config.id) {
                    t("mcpClient.connecting")
                } else {
                    t("mcpClient.reconnect")
                }
            } else if state.is_connecting(&config.id) {
                t("mcpClient.connecting")
            } else {
                t("mcpClient.connect")
            };
            let key = if server_error.is_some() {
                format!("mcp-config-reconnect-{}", config.id)
            } else {
                format!("mcp-config-connect-{}", config.id)
            };
            let mut button = Button::new(label)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::ExtraLarge);
            if state.mcp_connecting {
                button = button.state(State::Disabled).disabled(true);
            } else {
                button = button.on_optional_press_with(&self.callbacks.on_connect, &config.id);
            }
            head = head.child(button.build_keyed(k, key));
        }

        let edit = Button::new(t("mcpClient.edit"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .on_optional_press_with(&self.callbacks.on_edit, &config.id);
        head = head.child(edit.build_keyed(k, format!("mcp-config-edit-{}", config.id)));

        let delete = Button::new(t("mcpClient.delete"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .on_optional_press_with(&self.callbacks.on_delete, &config.id);
        head = head.child(delete.build_keyed(k, format!("mcp-config-delete-{}", config.id)));

        card = card.child(head);

        if let Some(message) = server_error {
            let on_clear = self.callbacks.on_clear_server_error.clone();
            card = card.child(danger_strip::<S>(
                k,
                format!("mcp-config-error-{}", config.id),
                message,
                t("common.close"),
                on_clear.map(|f| {
                    let id = config.id.clone();
                    Rc::new(move |s: &mut S| f(s, id.clone())) as Rc<dyn Fn(&mut S)>
                }),
            ));
        }

        card
    }

    fn build_form(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let dark = self.dark;

        let mut form = layout::full_column("mcp-server-form")
            .px(12.0)
            .py(12.0)
            .gap(12.0)
            .framed(k, k.radius.md, k.c.layer_01);

        let id_lens = Rc::clone(&self.id_edit);
        let id_input = TextField::standard("mcp-server-id", &state.draft.id)
            .height(36.0)
            .placeholder("my-mcp-server")
            .disabled(state.editing_id.is_some())
            .on_edit::<S>(move |s: &mut S| id_lens(s));
        let id_col = layout::stack("mcp-server-id-wrap", 4.0).child(id_input.build(dark));
        let id_col = if state.id_invalid() {
            id_col.child(k.error_text(t("mcpClient.invalidId"), TextStyle::new(12.0, 400.0)))
        } else {
            id_col
        };
        form = form.child(plain_row(k, "mcp-server-form-id", "ID", id_col));

        let name_lens = Rc::clone(&self.name_edit);
        let name_input = TextField::standard("mcp-server-name", &state.draft.name)
            .height(36.0)
            .placeholder("My Server")
            .on_edit::<S>(move |s: &mut S| name_lens(s));
        form = form.child(plain_row(
            k,
            "mcp-server-form-name",
            t("mcpClient.serverName"),
            name_input.build(dark),
        ));

        let command = if let Some(f) = &self.callbacks.on_browse_command {
            let f = Rc::clone(f);
            let lens = Rc::clone(&self.command_edit);
            PathInput::new("mcp-server-command", &state.draft.command)
                .height(36.0)
                .placeholder("/usr/local/bin/my-mcp")
                .on_browse(move |s: &mut S| f(s))
                .on_edit(move |s: &mut S| lens(s))
        } else {
            let lens = Rc::clone(&self.command_edit);
            PathInput::new("mcp-server-command", &state.draft.command)
                .height(36.0)
                .placeholder("/usr/local/bin/my-mcp")
                .on_browse(|_s: &mut S| {})
                .on_edit(move |s: &mut S| lens(s))
        };
        form = form.child(plain_row(
            k,
            "mcp-server-form-command",
            t("mcpClient.command"),
            command.build(dark),
        ));

        let args_lens = Rc::clone(&self.args_edit);
        let args_edit_for_submit = Rc::clone(&self.args_edit);
        let args_label = t("mcpClient.args");
        let args_input = text_input(&state.draft.args, TextStyle::new(14.0, 400.0))
            .key("mcp-server-args")
            .label(args_label)
            .w_full()
            .min_h(76.0)
            .px(12.0)
            .py(8.0)
            .field_frame(k, state.draft.args.focused)
            .placeholder("--flag1\n--flag2", k.c.text_faint)
            .caret(k.c.text_base, k.selection())
            .on_edit(move |s: &mut S| args_lens(s))
            .on_submit(move |s: &mut S, _| args_edit_for_submit(s).insert("\n"));
        form = form.child(plain_row(
            k,
            "mcp-server-form-args",
            args_label,
            args_input,
        ));

        let mut env_head = layout::aligned_row("mcp-server-env-head", 8.0).justify_between();
        env_head =
            env_head.child(k.muted_text(t("mcpClient.envVars"), TextStyle::new(14.0, 400.0)));
        let add_env = button::small(format!("+ {}", t("mcpClient.addEnv")), ButtonVariant::Ghost)
            .on_optional_press(&self.callbacks.on_add_env);
        env_head = env_head.child(add_env.build_keyed(k, "mcp-add-env"));

        let mut env = layout::stack("mcp-server-env", 8.0).child(env_head);
        if state.env_rows.is_empty() {
            env = env.child(k.muted_text(t("mcpClient.noEnvVars"), TextStyle::new(12.0, 400.0)));
        }
        for (i, row_edit) in state.env_rows.iter().enumerate() {
            let key_lens = Rc::clone(&self.env_key_edit);
            let value_lens = Rc::clone(&self.env_value_edit);
            let mut row_el = layout::aligned_row(format!("mcp-env-row-{i}"), 8.0);
            let key_input = TextField::standard(format!("mcp-env-key-{i}"), &row_edit.key)
                .height(36.0)
                .placeholder(t("mcpClient.envKey"))
                .grow()
                .on_edit::<S>(move |s: &mut S| key_lens(s, i));
            let value_input = TextField::standard(format!("mcp-env-value-{i}"), &row_edit.value)
                .height(36.0)
                .placeholder(t("mcpClient.envValue"))
                .grow()
                .on_edit::<S>(move |s: &mut S| value_lens(s, i));
            let remove = button::small("", ButtonVariant::Ghost)
                .icon(&ICON_TRASH)
                .help(t("mcpClient.removeEnv"))
                .on_optional_press_with(&self.callbacks.on_remove_env, &i);
            row_el = row_el
                .child(key_input.build(dark))
                .child(value_input.build(dark))
                .child(remove.build_keyed(k, format!("mcp-env-remove-{i}")));
            env = env.child(row_el);
        }
        form = form.child(env);

        for (spec, callback) in [
            (
                ToggleRowSpec::new(
                    "mcp-form-enabled",
                    t("mcpClient.enabled"),
                    state.draft.enabled,
                ),
                &self.callbacks.on_draft_enabled,
            ),
            (
                ToggleRowSpec::new(
                    "mcp-form-enabled-for-ai",
                    t("mcpClient.enabledForAi"),
                    state.draft.enabled_for_ai,
                ),
                &self.callbacks.on_draft_enabled_for_ai,
            ),
        ] {
            let change = callback.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
            form.push_child(toggle_row(k, layer, spec, change));
        }

        if state.save_error.is_some() || state.id_duplicate() {
            let message = state
                .save_error
                .map(|key| t(key))
                .unwrap_or_else(|| t("mcpClient.duplicateId"));
            form = form.child(
                k.error_text(message, TextStyle::new(12.0, 400.0))
                    .key("mcp-server-form-error"),
            );
        }

        let mut buttons = row().key("mcp-server-form-buttons").gap(8.0);
        let mut save = Button::new(if state.saving {
            t("mcpClient.saving")
        } else {
            t("mcpClient.save")
        })
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::ExtraLarge);
        if state.save_disabled() {
            save = save.state(State::Disabled).disabled(true);
        } else {
            save = save.on_optional_press(&self.callbacks.on_save);
        }
        let cancel = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .on_optional_press(&self.callbacks.on_cancel);
        buttons = buttons
            .child(save.build_keyed(k, "mcp-save"))
            .child(cancel.build_keyed(k, "mcp-server-cancel"));
        form = form.child(buttons);

        form
    }

    fn add_server_button(&self, k: &Kit) -> El {
        let add = Button::new(t("mcpClient.addServer"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .on_optional_press(&self.callbacks.on_add_server);
        layout::full_row("mcp-add-server-row").child(add.build_keyed(k, "mcp-add-server"))
    }

    fn runtime_server_row(&self, k: &Kit, layer: &mut Vec<El>, server: &McpClientStatus) -> El {
        let state = self.state;
        let expanded = state.expanded_servers.contains(&server.server_id);
        let server_tools = state.tools_for(&server.server_id);

        let mut card = layout::full_column(format!("mcp-runtime-server-{}", server.server_id))
            .px(8.0)
            .py(8.0)
            .gap(8.0)
            .framed(k, k.radius.md, k.c.surface_base);

        let mut head = layout::aligned_row(format!("mcp-runtime-head-{}", server.server_id), 8.0);

        let mut trigger = row()
            .key(format!("mcp-server-tools-toggle-{}", server.server_id))
            .flex_width()
            .gap(4.0)
            .center_y();
        let chevron = if expanded {
            &ICON_CHEVRON_DOWN
        } else {
            &ICON_CHEVRON_RIGHT
        };
        trigger = trigger.child(icon(chevron, 14.0));
        trigger =
            trigger.child(k.base_text(server.server_name.clone(), TextStyle::new(14.0, 400.0)));
        trigger = trigger.child(k.muted_text(
            format!("({} {})", server.tools_count, t("mcpClient.tools")),
            TextStyle::new(12.0, 400.0),
        ));
        trigger =
            trigger.on_optional_press_with(&self.callbacks.on_toggle_tools, &server.server_id);
        head = head.child(trigger);

        let disconnect = Button::new(t("mcpClient.disconnect"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .on_optional_press_with(&self.callbacks.on_disconnect, &server.server_id);
        head = head.child(
            disconnect.build_keyed(k, format!("mcp-server-disconnect-{}", server.server_id)),
        );
        card = card.child(head);

        if expanded && !server_tools.is_empty() {
            let mut tools = layout::full_column(format!("mcp-server-tools-{}", server.server_id))
                .pt(8.0)
                .gap(4.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base);
            tools = tools.child(k.muted_text(t("mcpClient.toolList"), TextStyle::new(11.0, 500.0)));
            for tool in &server_tools {
                let mut item = col()
                    .key(format!("mcp-server-tool-{}", tool.qualified_name))
                    .px(8.0)
                    .py(6.0)
                    .gap(2.0)
                    .radius(k.radius.sm)
                    .border(1.0, k.c.border_muted)
                    .fill(k.c.layer_01);
                let mut name_row = row().gap(4.0).center_y();
                name_row = name_row
                    .child(k.base_text(tool.tool_name.clone(), TextStyle::new(14.0, 500.0)));
                if let Some(description) = &tool.description {
                    name_row = name_row.child(
                        SettingHint::new(
                            format!("mcp-server-tool-hint-{}", tool.qualified_name),
                            tool.tool_name.clone(),
                            description.clone(),
                        )
                        .build(k, layer),
                    );
                }
                item = item.child(name_row);
                item = item
                    .child(k.muted_text(tool.qualified_name.clone(), TextStyle::new(12.0, 400.0)));
                tools = tools.child(item);
            }
            card = card.child(tools);
        }
        if expanded && server_tools.is_empty() {
            card = card.child(k.muted_text(t("mcpClient.noTools"), TextStyle::new(12.0, 400.0)));
        }

        card
    }
}

fn danger_strip<S: 'static>(
    k: &Kit,
    key: String,
    message: &str,
    close_label: &str,
    on_close: Option<Rc<dyn Fn(&mut S)>>,
) -> El {
    let mut strip = layout::full_row(key.clone())
        .px(12.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .radius(k.radius.md)
        .border(1.0, k.alpha(k.c.danger.fg, 0.3))
        .fill(k.alpha(k.c.danger.fg, 0.1));
    strip = strip.child(k.error_text(message.to_owned(), TextStyle::new(12.0, 400.0)));
    let close = button::small(close_label, ButtonVariant::Ghost).on_optional_press(&on_close);
    strip = strip.child(close.build_keyed(k, format!("{key}-close")));
    strip
}
