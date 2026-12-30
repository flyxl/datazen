use super::*;
use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography::KitText;

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The Cursor/Claude agent config snippet card.
    pub(super) fn snippet_card(&self, k: &Kit, layer: &mut Vec<El>, now: f64) -> El {
        let state = self.state;
        let snippet = build_mcp_agent_snippet(state.agent_target, &self.app_executable_path);

        let mut card = layout::full_column("mcp-agent-snippet")
            .padding(12.0)
            .gap(8.0)
            .framed(k, k.radius.md, k.c.surface_base);

        let mut head = row().key("mcp-agent-head").gap(8.0).center_y();
        for target in [McpAgentTarget::Cursor, McpAgentTarget::Claude] {
            let selected = state.agent_target == target;
            let label = match target {
                McpAgentTarget::Cursor => t("mcp.config.cursor"),
                McpAgentTarget::Claude => t("mcp.config.claude"),
            };
            let mut tab = button::small(
                label,
                if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                },
            );
            if !selected {
                if let Some(f) = &self.callbacks.on_set_agent_target {
                    let f = Rc::clone(f);
                    tab = tab.on_press(move |s: &mut S| f(s, target));
                }
            }
            head = head.child(tab.build_keyed(k, format!("mcp-agent-tab-{}", target_key(target))));
        }
        let tab_label = match state.agent_target {
            McpAgentTarget::Cursor => t("mcp.config.cursor"),
            McpAgentTarget::Claude => t("mcp.config.claude"),
        };
        head = head.child(
            SettingHint::new(
                format!("mcp-agent-hint-{}", target_key(state.agent_target)),
                tab_label.to_owned(),
                format!("{} {}", t("mcp.usage"), t("mcp.config.commandHint")),
            )
            .build(k, layer),
        );
        let mut copy = button::small(
            if state.copied(now) {
                t("mcp.config.copied")
            } else {
                t("mcp.config.copy")
            },
            ButtonVariant::Ghost,
        );
        if let Some(f) = &self.callbacks.on_copy_snippet {
            let f = Rc::clone(f);
            copy = copy.on_press(move |s: &mut S| f(s));
        }
        head = head.child(copy.build_keyed(k, "mcp-agent-copy"));
        card = card.child(head);

        let i18n = UseI18n::new();
        card = card.child(
            k.muted_text(
                i18n.t_with_params("mcp.config.pathHint", &[("path", snippet.config_path_hint)]),
                TEXT_XS,
            )
            .key("mcp-agent-path"),
        );
        card = card.child(
            crate::ui::typography::muted_code(k, snippet.json.clone()).key("mcp-agent-json"),
        );
        card
    }

    /// The exposed-tools list.
    pub(super) fn tools_block(&self, k: &Kit, layer: &mut Vec<El>, now: f64) -> El {
        let state = self.state;

        let mut block = layout::stack("mcp-tools", 8.0);

        let mut head = layout::aligned_row("mcp-tools-title", 8.0).justify_between();
        let title = row()
            .gap(4.0)
            .center_y()
            .child(k.base_text(t("mcp.tools"), TEXT_SM_MEDIUM))
            .child(
                SettingHint::new(
                    "mcp-tools-hint".to_owned(),
                    t("mcp.tools").to_owned(),
                    format!(
                        "{} {}",
                        t("mcp.tools.description"),
                        t("mcp.tools.applyHint")
                    ),
                )
                .build(k, layer),
            );
        let mut actions = row().gap(8.0).center_y();
        let mut enable_all = button::small(t("mcp.tools.enableAll"), ButtonVariant::Ghost);
        if let Some(f) = &self.callbacks.on_enable_all {
            let f = Rc::clone(f);
            enable_all = enable_all.on_press(move |s: &mut S| f(s));
        }
        let mut disable_all = button::small(t("mcp.tools.disableAll"), ButtonVariant::Ghost);
        if let Some(f) = &self.callbacks.on_disable_all {
            let f = Rc::clone(f);
            disable_all = disable_all.on_press(move |s: &mut S| f(s));
        }
        actions = actions
            .child(enable_all.build_keyed(k, "mcp-tools-enable-all"))
            .child(k.muted_text("|", TEXT_XS))
            .child(disable_all.build_keyed(k, "mcp-tools-disable-all"));
        head = head.child(title).child(actions);
        block = block.child(head);

        let mut list = layout::stack("mcp-tools-list", 4.0);
        for tool in &state.all_tools {
            let enabled = !state.disabled_tools.iter().any(|n| n == tool);
            let mut switch = Switch::new(format!("mcp-tool-{tool}"), enabled)
                .label(tool.clone())
                .hide_label();
            if let Some(f) = &self.callbacks.on_toggle_tool {
                let f = Rc::clone(f);
                let tool = tool.clone();
                switch = switch.on_toggle(move |s: &mut S| f(s, tool.clone()));
            }
            list = list.child(
                layout::full_row(format!("mcp-tool-row-{tool}"))
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .framed(k, k.radius.md, k.c.surface_base)
                    .child(k.base_text(
                        tool.clone(),
                        TextStyle {
                            size: 14.0,
                            ..k.ty.mono
                        },
                    ))
                    .child(switch.build(k)),
            );
        }
        block = block.child(list);
        block = block.child(self.tools_save_row(k, now));
        block
    }

    /// The tools block's saved line + save button (also the no-tools
    /// dirty fallback, verbatim: no disabled rule there).
    pub(super) fn tools_save_row(&self, k: &Kit, now: f64) -> El {
        let state = self.state;
        let mut footer = row().key("mcp-tools-footer").gap(12.0).center_y();
        if !state.draft_override && state.tools_saved(now) {
            footer = footer.child(
                k.success_text(t("mcp.saved"), TEXT_XS)
                    .key("mcp-tools-saved"),
            );
        }
        if !state.draft_override {
            let mut save = Button::new(t("common.save"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Regular);
            if !state.all_tools.is_empty() && !state.tools_dirty() {
                save = save.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.callbacks.on_save_tools {
                let f = Rc::clone(f);
                save = save.on_press(move |s: &mut S| f(s));
            }
            footer = footer.child(save.build_keyed(k, "mcp-tools-save"));
        }
        footer
    }

    /// The audit log block.
    pub(super) fn audit_block(&self, k: &Kit, layer: &mut Vec<El>, dark: bool) -> El {
        let state = self.state;
        let _ = k;
        let _ = layer;

        let mut block = layout::stack("mcp-audit", 8.0);

        let mut head = layout::aligned_row("mcp-audit-head", 12.0).justify_between();
        head = head.child(
            col()
                .key("mcp-audit-head-meta")
                .gap(2.0)
                .child(k.base_text(t("mcp.audit.title"), TEXT_SM_MEDIUM))
                .child(k.muted_text(t("mcp.audit.description"), TEXT_XS)),
        );
        let mut refresh = button::small(t("mcp.audit.refresh"), ButtonVariant::Ghost);
        if state.audit_loading {
            refresh = refresh.state(State::Disabled).disabled(true);
        } else if let Some(f) = &self.callbacks.on_refresh_audit {
            let f = Rc::clone(f);
            refresh = refresh.on_press(move |s: &mut S| f(s));
        }
        head = head.child(refresh.build_keyed(k, "mcp-audit-refresh"));
        block = block.child(head);

        if let Some(message) = &state.audit_error {
            block = block.child(error_line(k, "mcp-audit-error", message));
        } else if state.audit_rows.is_empty() && !state.audit_loading {
            block = block.child(
                k.muted_text(t("mcp.audit.empty"), TEXT_XS)
                    .key("mcp-audit-empty"),
            );
        }

        if !state.audit_rows.is_empty() {
            let columns = [
                Column::new(t("mcp.audit.when").to_owned()),
                Column::new(t("mcp.audit.who").to_owned()),
                Column::new(t("mcp.audit.connection").to_owned()),
                Column::new(t("mcp.audit.tool").to_owned()),
                Column::new(t("mcp.audit.decision").to_owned()),
                Column::new(t("mcp.audit.requestId").to_owned()),
                Column::new(t("mcp.audit.rows").to_owned()),
            ];
            let table = DataTable::new("mcp-audit-table", &columns)
                .rows(state.audit_rows.iter().map(audit_row))
                .empty_text(t("mcp.audit.empty").to_owned())
                .label(t("mcp.audit.title").to_owned());
            block = block.child(table.build(dark));
        }
        block
    }
}
/// One audit row → the table atom's row shape (the same cells React's
/// `<td>`s print, `—` for the nullables).
fn audit_row(record: &McpAuditRecordVm) -> Row {
    let connection = match (
        &record.connection_id,
        &record.database_name,
        &record.namespace,
    ) {
        (None, _, _) => "—".to_owned(),
        (Some(id), db, ns) => {
            let mut text = id.clone();
            if let Some(db) = db {
                text.push('/');
                text.push_str(db);
            }
            if let Some(ns) = ns {
                text.push('/');
                text.push_str(ns);
            }
            text
        }
    };
    Row {
        key: Some(record.id.clone()),
        cells: vec![
            CellValue::new(record.created_at.clone()).mono().muted(),
            CellValue::new(record.principal_id.clone()).mono(),
            CellValue::new(connection).mono(),
            CellValue::new(record.tool.clone()).mono(),
            CellValue::new(record.decision.as_str().to_owned()),
            CellValue::new(record.request_id.clone().unwrap_or_else(|| "—".to_owned()))
                .mono()
                .muted(),
            CellValue::new(
                record
                    .row_count
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".to_owned()),
            ),
        ],
    }
}
