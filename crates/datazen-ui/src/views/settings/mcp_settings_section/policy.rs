use super::*;
use crate::ui::button::KeyedButton;
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography::KitText;

impl<'a, S: 'static> McpSettingsSection<'a, S> {
    /// The three permission mode cards.
    pub(super) fn permission_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let selected_mode = state.settings.mcp_permission_mode.unwrap_or_default();
        let mut list = layout::stack("mcp-permission-list", 8.0);
        for mode in McpPermissionMode::ALL {
            let selected = selected_mode == mode;
            let (label_key, hint_key) = mode_labels(mode);
            let mut card = layout::full_row(format!("mcp-permission-{}", mode.as_str()))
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
            if let Some(f) = &self.callbacks.on_permission_change {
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
            k.muted_text(t("mcp.allowlist.empty"), TEXT_XS)
        } else {
            let mut list = layout::stack("mcp-allowlist", 4.0);
            for connection in &state.connections {
                let checked = state.allowed_ids.iter().any(|id| id == &connection.id);
                let mut checkbox =
                    Checkbox::new(format!("mcp-allowlist-{}", connection.id), checked)
                        .label(connection.name.clone());
                if let Some(f) = &self.callbacks.on_toggle_allowed {
                    let f = Rc::clone(f);
                    let id = connection.id.clone();
                    checkbox = checkbox.on_toggle(move |s: &mut S| f(s, id.clone()));
                }
                let short_id: String = connection.id.chars().take(8).collect();
                list = list.child(
                    layout::full_row(format!("mcp-allowlist-row-{}", connection.id))
                        .px(12.0)
                        .py(8.0)
                        .gap(8.0)
                        .center_y()
                        .framed(k, k.radius.md, k.c.surface_base)
                        .child(checkbox.build(k).grow(1.0).min_w(0.0))
                        .child(k.muted_text(
                            short_id,
                            TextStyle {
                                size: 12.0,
                                ..k.ty.mono
                            },
                        )),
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
                k.success_text(t("mcp.scope.saved"), TEXT_XS)
                    .key("mcp-scope-saved"),
            );
        }
        if !state.draft_override {
            let mut save = Button::new(t("mcp.scope.save"))
                .variant(ButtonVariant::Submit) // React primary
                .control_size(ControlSize::Regular);
            if !state.scope_dirty() {
                save = save.state(State::Disabled).disabled(true);
            } else if let Some(f) = &self.callbacks.on_save_scope {
                let f = Rc::clone(f);
                save = save.on_press(move |s: &mut S| f(s));
            }
            footer = footer.child(save.build_keyed(k, "mcp-scope-save"));
        }

        let content = layout::stack("mcp-scope", 12.0)
            .child(
                col()
                    .key("mcp-scope-databases-wrap")
                    .gap(4.0)
                    .child(k.muted_text(t("mcp.scope.databases"), TEXT_XS))
                    .child(db_input.build(dark)),
            )
            .child(
                col()
                    .key("mcp-scope-namespaces-wrap")
                    .gap(4.0)
                    .child(k.muted_text(t("mcp.scope.namespaces"), TEXT_XS))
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
