use super::*;

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The three permission mode cards.
    pub(super) fn permission_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let selected_mode = state.settings.mcp_permission_mode.unwrap_or_default();
        let mut list = col().key("mcp-permission-list").w_full().gap(8.0);
        for mode in McpPermissionMode::ALL {
            let selected = selected_mode == mode;
            let (label_key, hint_key) = mode_labels(mode);
            let mut card = row()
                .key(format!("mcp-permission-{}", mode.as_str()))
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .center_y()
                .radius(k.radius.md)
                .border(
                    1.0,
                    if selected {
                        k.c.border_focus
                    } else {
                        k.c.border_base
                    },
                )
                .fill(if selected {
                    k.alpha(k.c.border_focus, 0.05)
                } else {
                    k.c.surface_base
                });
            let mut radio =
                Checkbox::new(format!("mcp-permission-radio-{}", mode.as_str()), selected)
                    .label(t(label_key));
            if let Some(f) = &self.on_permission_change {
                let f = Rc::clone(f);
                radio = radio.on_toggle(move |s: &mut S| f(s, mode));
            }
            card = card.child(radio.build(k).grow(1.0).min_w(0.0));
            card = card.child(
                SettingHint::new(
                    format!("mcp-permission-hint-{}", mode.as_str()),
                    t(label_key).to_owned(),
                    t(hint_key).to_owned(),
                )
                .build(k, layer),
            );
            list = list.child(card);
        }
        setting_row(
            k,
            layer,
            "mcp-permission-row".to_owned(),
            t("mcp.permission.title"),
            Some(t("mcp.permission.applyHint")),
            list,
        )
    }

    /// The connection allowlist.
    pub(super) fn allowlist_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let content = if state.connections.is_empty() {
            text(t("mcp.allowlist.empty"))
                .font(TEXT_XS)
                .color(k.c.text_muted)
        } else {
            let mut list = col().key("mcp-allowlist").w_full().gap(4.0);
            for connection in &state.connections {
                let checked = state.allowed_ids.iter().any(|id| id == &connection.id);
                let mut checkbox =
                    Checkbox::new(format!("mcp-allowlist-{}", connection.id), checked)
                        .label(connection.name.clone());
                if let Some(f) = &self.on_toggle_allowed {
                    let f = Rc::clone(f);
                    let id = connection.id.clone();
                    checkbox = checkbox.on_toggle(move |s: &mut S| f(s, id.clone()));
                }
                let short_id: String = connection.id.chars().take(8).collect();
                list = list.child(
                    row()
                        .key(format!("mcp-allowlist-row-{}", connection.id))
                        .w_full()
                        .px(12.0)
                        .py(8.0)
                        .gap(8.0)
                        .center_y()
                        .radius(k.radius.md)
                        .border(1.0, k.c.border_base)
                        .fill(k.c.surface_base)
                        .child(checkbox.build(k).grow(1.0).min_w(0.0))
                        .child(
                            text(short_id)
                                .font(TextStyle {
                                    size: 12.0,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_muted),
                        ),
                );
            }
            list
        };
        setting_row(
            k,
            layer,
            "mcp-allowlist-row".to_owned(),
            t("mcp.allowlist.title"),
            Some(&format!(
                "{} {}",
                t("mcp.allowlist.description"),
                t("mcp.allowlist.applyHint")
            )),
            content,
        )
    }

    /// The database/namespace scope block.
    pub(super) fn scope_block(&self, k: &Kit, layer: &mut Vec<El>, dark: bool) -> El {
        let state = self.state;

        let db_lens = Rc::clone(&self.database_scope_edit);
        let db_input = TextField::new("mcp-scope-databases", &state.database_scope)
            .w_full()
            .placeholder(t("mcp.scope.placeholder"))
            .on_edit::<S>(move |s: &mut S| db_lens(s));
        let ns_lens = Rc::clone(&self.namespace_scope_edit);
        let ns_input = TextField::new("mcp-scope-namespaces", &state.namespace_scope)
            .w_full()
            .placeholder(t("mcp.scope.placeholder"))
            .on_edit::<S>(move |s: &mut S| ns_lens(s));

        let mut footer = row().key("mcp-scope-footer").gap(12.0).center_y();
        if state.scope_saved(self.now) {
            footer = footer.child(
                text(t("mcp.scope.saved"))
                    .key("mcp-scope-saved")
                    .font(TEXT_XS)
                    .color(k.c.success.fg),
            );
        }
        if !state.draft_override {
            let mut save = Button::new(t("mcp.scope.save"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Regular);
            if !state.scope_dirty() {
                save = save.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.on_save_scope {
                let f = Rc::clone(f);
                save = save.on_press(move |s: &mut S| f(s));
            }
            footer = footer.child(save.build(k).key("mcp-scope-save"));
        }

        let content = col()
            .key("mcp-scope")
            .w_full()
            .gap(12.0)
            .child(
                col()
                    .key("mcp-scope-databases-wrap")
                    .gap(4.0)
                    .child(
                        text(t("mcp.scope.databases"))
                            .font(TEXT_XS)
                            .color(k.c.text_muted),
                    )
                    .child(db_input.build(dark)),
            )
            .child(
                col()
                    .key("mcp-scope-namespaces-wrap")
                    .gap(4.0)
                    .child(
                        text(t("mcp.scope.namespaces"))
                            .font(TEXT_XS)
                            .color(k.c.text_muted),
                    )
                    .child(ns_input.build(dark)),
            )
            .child(footer);

        setting_row(
            k,
            layer,
            "mcp-scope-row".to_owned(),
            t("mcp.scope.title"),
            Some(&format!(
                "{} {}",
                t("mcp.scope.description"),
                t("mcp.scope.hint")
            )),
            content,
        )
    }
}
