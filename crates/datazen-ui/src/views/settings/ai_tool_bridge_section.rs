
use crate::ui::prelude::*;
use datazen_ui_api::types::wapp::WappSummary;
use std::rc::Rc;

use crate::icons::{ICON_BOT, ICON_WORKFLOWS};
use crate::views::settings::ai_settings_section::section_title;
use crate::views::settings::settings_ui::{toggle_row, ToggleRow as ToggleRowSpec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeWorkflowVm {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Default)]
pub struct AiToolBridgeSectionState {
    workflows: Vec<BridgeWorkflowVm>,
    workflow_error: Option<String>,
}

impl AiToolBridgeSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn workflows(&self) -> &[BridgeWorkflowVm] {
        &self.workflows
    }

    pub fn workflow_error(&self) -> Option<&str> {
        self.workflow_error.as_deref()
    }

    pub fn note_workflow_rows(&mut self, rows: Option<Vec<BridgeWorkflowVm>>) {
        self.workflows = rows.unwrap_or_default();
        self.workflow_error = None;
    }

    pub(crate) fn clear_workflow_error(&mut self) {
        self.workflow_error = None;
    }

    pub fn note_workflow_error(&mut self, message: String) {
        self.workflow_error = Some(message);
    }
}

pub struct AiToolBridgeSection<'a, S: 'static> {
    key: &'a str,
    state: &'a AiToolBridgeSectionState,
    wapps: &'a [WappSummary],
    plugin_ids: &'a [String],
    workflow_ids: &'a [String],
    on_toggle_plugin: Option<Rc<dyn Fn(&mut S, String, bool)>>,
    on_toggle_workflow: Option<Rc<dyn Fn(&mut S, String, bool)>>,
}

impl<'a, S: 'static> AiToolBridgeSection<'a, S> {
    pub fn new(
        state: &'a AiToolBridgeSectionState,
        wapps: &'a [WappSummary],
        plugin_ids: &'a [String],
        workflow_ids: &'a [String],
    ) -> Self {
        Self {
            key: "ai-tool-bridge-section",
            state,
            wapps,
            plugin_ids,
            workflow_ids,
            on_toggle_plugin: None,
            on_toggle_workflow: None,
        }
    }

    crate::ui::callbacks! {
        on_toggle_plugin(&mut S, String, bool);
        on_toggle_workflow(&mut S, String, bool);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let key = self.key;

        let section = layout::stack(key.to_owned(), 16.0).child(section_title(
            &k,
            layer,
            format!("{key}-title"),
            t("settings.ai.toolsTitle"),
            t("settings.ai.toolsHint"),
        ));

        let mut card = layout::stack(format!("{key}-card"), 12.0)
            .px(16.0)
            .py(16.0)
            .framed(k, k.radius.xl, k.c.surface_base);

        card = card.child(
            layout::aligned_row(format!("{key}-plugins-head"), 8.0)
                .child(icon(&ICON_BOT, 14.0).color(k.c.text_muted))
                .child(k.muted_text(
                    t("settings.ai.toolsPlugins").to_owned(),
                    crate::ui::typography::SMALL_MEDIUM,
                )),
        );

        let mut bridge_plugins = self
            .wapps
            .iter()
            .filter_map(|wapp| {
                let tools = wapp.ai_tools.as_deref().filter(|tools| !tools.is_empty())?;
                Some((wapp, tools))
            })
            .peekable();
        if bridge_plugins.peek().is_none() {
            card = card.child(
                k.muted_text(
                    t("settings.ai.toolsNoPlugins").to_owned(),
                    crate::ui::typography::SMALL,
                )
                .key(format!("{key}-plugins-empty")),
            );
        } else {
            for (wapp, tools) in bridge_plugins {
                let enabled = self.plugin_ids.iter().any(|id| id == &wapp.id);
                let hint = if wapp.enabled {
                    let mut hint = format!("{} · ", wapp.id);
                    for (index, tool) in tools.iter().enumerate() {
                        if index != 0 {
                            hint.push_str(", ");
                        }
                        hint.push_str(&tool.name);
                        if tool.read_only {
                            hint.push_str(" (read-only)");
                        }
                    }
                    hint
                } else {
                    t("settings.ai.toolsPluginDisabled").to_owned()
                };
                let on_toggle = self.on_toggle_plugin.as_ref().map(Rc::clone);
                let id = wapp.id.clone();
                card = card.child(toggle_row::<S>(
                    &k,
                    layer,
                    ToggleRowSpec {
                        key: format!("ai-plugin-tool-{}", wapp.id),
                        label: &wapp.name,
                        hint: Some(&hint),
                        checked: enabled,
                        disabled: !wapp.enabled,
                    },
                    Rc::new(move |state, next| {
                        if let Some(on_toggle) = &on_toggle {
                            on_toggle(state, id.clone(), next);
                        }
                    }),
                ));
            }
        }

        card = card.child(
            layout::aligned_row(format!("{key}-workflows-head"), 8.0)
                .pt(13.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base.alpha(0.6))
                .child(icon(&ICON_WORKFLOWS, 14.0).color(k.c.text_muted))
                .child(k.muted_text(
                    t("settings.ai.toolsWorkflows").to_owned(),
                    crate::ui::typography::SMALL_MEDIUM,
                )),
        );

        card.push_some(self.state.workflow_error.as_ref(), |error| {
            k.error_text(error.clone(), crate::ui::typography::SMALL)
                .selectable(true)
                .key(format!("{key}-error"))
        });
        if self.state.workflows.is_empty() && self.state.workflow_error.is_none() {
            card = card.child(
                k.muted_text(
                    t("settings.ai.toolsNoWorkflows").to_owned(),
                    crate::ui::typography::SMALL,
                )
                .key(format!("{key}-workflows-empty")),
            );
        } else {
            for workflow in &self.state.workflows {
                let enabled = self.workflow_ids.iter().any(|id| id == &workflow.id);
                let hint = if workflow.description.is_empty() {
                    workflow.id.clone()
                } else {
                    workflow.description.clone()
                };
                let on_toggle = self.on_toggle_workflow.as_ref().map(Rc::clone);
                let id = workflow.id.clone();
                card = card.child(toggle_row::<S>(
                    &k,
                    layer,
                    ToggleRowSpec::new(
                        format!("ai-workflow-tool-{}", workflow.id),
                        &workflow.name,
                        enabled,
                    )
                    .hint(&hint),
                    Rc::new(move |state, next| {
                        if let Some(on_toggle) = &on_toggle {
                            on_toggle(state, id.clone(), next);
                        }
                    }),
                ));
            }
        }

        section.child(card)
    }
}

#[cfg(test)]
mod tests;
