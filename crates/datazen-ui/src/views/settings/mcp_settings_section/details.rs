use super::*;

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The Cursor/Claude agent config snippet card.
    pub(super) fn snippet_card(&self, k: &Kit, layer: &mut Vec<El>, now: f64) -> El {
        let state = self.state;
        let snippet = build_mcp_agent_snippet(state.agent_target, &self.app_executable_path);

        let mut card = col()
            .key("mcp-agent-snippet")
            .w_full()
            .padding(12.0)
            .gap(8.0)
            .radius(k.radius.md)
            .border(1.0, k.c.border_base)
            .fill(k.c.surface_base);

        let mut head = row().key("mcp-agent-head").gap(8.0).center_y();
        for target in [McpAgentTarget::Cursor, McpAgentTarget::Claude] {
            let selected = state.agent_target == target;
            let label = match target {
                McpAgentTarget::Cursor => t("mcp.config.cursor"),
                McpAgentTarget::Claude => t("mcp.config.claude"),
            };
            let mut tab = Button::new(label)
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Small);
            if !selected {
                if let Some(f) = &self.on_set_agent_target {
                    let f = Rc::clone(f);
                    tab = tab.on_press(move |s: &mut S| f(s, target));
                }
            }
            head = head.child(
                tab.build(k)
                    .key(format!("mcp-agent-tab-{}", target_key(target))),
            );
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
        let mut copy = Button::new(if state.copied(now) {
            t("mcp.config.copied")
        } else {
            t("mcp.config.copy")
        })
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small);
        if let Some(f) = &self.on_copy_snippet {
            let f = Rc::clone(f);
            copy = copy.on_press(move |s: &mut S| f(s));
        }
        head = head.child(copy.build(k).key("mcp-agent-copy"));
        card = card.child(head);

        let i18n = UseI18n::new();
        card = card.child(
            text(i18n.t_with_params("mcp.config.pathHint", &[("path", snippet.config_path_hint)]))
                .key("mcp-agent-path")
                .font(TEXT_XS)
                .color(k.c.text_muted),
        );
        card = card.child(
            text(snippet.json.clone())
                .key("mcp-agent-json")
                .font(k.ty.mono)
                .color(k.c.text_muted),
        );
        card
    }

    /// The exposed-tools list.
    pub(super) fn tools_block(&self, k: &Kit, layer: &mut Vec<El>, now: f64) -> El {
        let state = self.state;

        let mut block = col().key("mcp-tools").w_full().gap(8.0);

        let mut head = row()
            .key("mcp-tools-title")
            .w_full()
            .gap(8.0)
            .center_y()
            .justify_between();
        let title = row()
            .gap(4.0)
            .center_y()
            .child(
                text(t("mcp.tools"))
                    .font(TEXT_SM_MEDIUM)
                    .color(k.c.text_base),
            )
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
        let mut enable_all = Button::new(t("mcp.tools.enableAll"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small);
        if let Some(f) = &self.on_enable_all {
            let f = Rc::clone(f);
            enable_all = enable_all.on_press(move |s: &mut S| f(s));
        }
        let mut disable_all = Button::new(t("mcp.tools.disableAll"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small);
        if let Some(f) = &self.on_disable_all {
            let f = Rc::clone(f);
            disable_all = disable_all.on_press(move |s: &mut S| f(s));
        }
        actions = actions
            .child(enable_all.build(k).key("mcp-tools-enable-all"))
            .child(text("|").font(TEXT_XS).color(k.c.text_muted))
            .child(disable_all.build(k).key("mcp-tools-disable-all"));
        head = head.child(title).child(actions);
        block = block.child(head);

        let mut list = col().key("mcp-tools-list").w_full().gap(4.0);
        for tool in &state.all_tools {
            let enabled = !state.disabled_tools.iter().any(|n| n == tool);
            let mut switch = Switch::new(format!("mcp-tool-{tool}"), enabled)
                .label(tool.clone())
                .hide_label();
            if let Some(f) = &self.on_toggle_tool {
                let f = Rc::clone(f);
                let tool = tool.clone();
                switch = switch.on_toggle(move |s: &mut S| f(s, tool.clone()));
            }
            list = list.child(
                row()
                    .key(format!("mcp-tool-row-{tool}"))
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .radius(k.radius.md)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.surface_base)
                    .child(
                        text(tool.clone())
                            .font(TextStyle {
                                size: 14.0,
                                ..k.ty.mono
                            })
                            .color(k.c.text_base),
                    )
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
                text(t("mcp.saved"))
                    .key("mcp-tools-saved")
                    .font(TEXT_XS)
                    .color(k.c.success.fg),
            );
        }
        if !state.draft_override {
            let mut save = Button::new(t("common.save"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Regular);
            if !state.all_tools.is_empty() && !state.tools_dirty() {
                save = save.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.on_save_tools {
                let f = Rc::clone(f);
                save = save.on_press(move |s: &mut S| f(s));
            }
            footer = footer.child(save.build(k).key("mcp-tools-save"));
        }
        footer
    }

    /// The audit log block.
    pub(super) fn audit_block(&self, k: &Kit, layer: &mut Vec<El>, dark: bool) -> El {
        let state = self.state;
        let _ = k;
        let _ = layer;

        let mut block = col().key("mcp-audit").w_full().gap(8.0);

        let mut head = row()
            .key("mcp-audit-head")
            .w_full()
            .gap(12.0)
            .center_y()
            .justify_between();
        head = head.child(
            col()
                .key("mcp-audit-head-meta")
                .gap(2.0)
                .child(
                    text(t("mcp.audit.title"))
                        .font(TEXT_SM_MEDIUM)
                        .color(k.c.text_base),
                )
                .child(
                    text(t("mcp.audit.description"))
                        .font(TEXT_XS)
                        .color(k.c.text_muted),
                ),
        );
        let mut refresh = Button::new(t("mcp.audit.refresh"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small);
        if state.audit_loading {
            refresh = refresh.state(State::Disabled).disabled(true);
        } else if let Some(f) = &self.on_refresh_audit {
            let f = Rc::clone(f);
            refresh = refresh.on_press(move |s: &mut S| f(s));
        }
        head = head.child(refresh.build(k).key("mcp-audit-refresh"));
        block = block.child(head);

        if let Some(message) = &state.audit_error {
            block = block.child(error_line(k, "mcp-audit-error", message));
        } else if state.audit_rows.is_empty() && !state.audit_loading {
            block = block.child(
                text(t("mcp.audit.empty"))
                    .key("mcp-audit-empty")
                    .font(TEXT_XS)
                    .color(k.c.text_muted),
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
