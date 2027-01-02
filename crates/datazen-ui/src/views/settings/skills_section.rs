

use crate::ui::prelude::*;
use std::rc::Rc;

use datazen_ui_api::{AiSkillSource, AiSkillSummary, AiSkillsSettings, DEFAULT_AI_SKILLS_SETTINGS};
use rune::TextEdit;

use super::settings_ui::{section_title, toggle_row, ToggleRow as ToggleRowSpec};
use crate::icons::ICON_REFRESH;
use crate::ui::path_input::PathInput;
use crate::ui::toggle::Checkbox;

const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0).lh(16.0);
const TEXT_XS_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0);
const TEXT_SM_MEDIUM: TextStyle = TextStyle::new(14.0, 500.0);
const TEXT_10: TextStyle = TextStyle::new(10.0, 400.0);

#[derive(Clone, PartialEq)]
pub struct SkillsSectionState {
    pub skills: AiSkillsSettings,
    pub custom_dir: TextEdit,
    pub listing: Vec<AiSkillSummary>,
    pub error: Option<String>,
    pub loading: bool,
    last_refresh_enabled: Option<bool>,
}

impl std::fmt::Debug for SkillsSectionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillsSectionState")
            .field("skills", &self.skills)
            .field("custom_dir", &self.custom_dir.text)
            .field("listing", &self.listing)
            .field("error", &self.error)
            .field("loading", &self.loading)
            .field("last_refresh_enabled", &self.last_refresh_enabled)
            .finish()
    }
}

impl SkillsSectionState {
    pub fn new(config_skills: Option<&AiSkillsSettings>) -> Self {
        let skills = normalize_ai_skills_settings(config_skills);
        let custom_dir = skills.custom_dir.clone().unwrap_or_default();
        Self {
            skills,
            custom_dir: TextEdit::new(custom_dir),
            listing: Vec::new(),
            error: None,
            loading: false,
            last_refresh_enabled: None,
        }
    }

    pub fn resync(&mut self, config_skills: Option<&AiSkillsSettings>) {
        let normalized = normalize_ai_skills_settings(config_skills);
        self.custom_dir = TextEdit::new(normalized.custom_dir.clone().unwrap_or_default());
        self.skills = normalized;
    }

    pub fn refresh_due(&mut self) -> bool {
        if self.last_refresh_enabled != Some(self.skills.enabled) {
            self.last_refresh_enabled = Some(self.skills.enabled);
            true
        } else {
            false
        }
    }

    pub fn begin_refresh(&mut self) -> bool {
        if !self.skills.enabled {
            self.listing.clear();
            self.loading = false;
            self.error = None;
            return false;
        }
        self.loading = true;
        self.error = None;
        true
    }

    pub fn note_listing(&mut self, listing: Vec<AiSkillSummary>) {
        self.listing = listing;
        self.loading = false;
    }

    pub fn note_refresh_error(&mut self, message: &str) {
        self.error = Some(message.to_owned());
        self.loading = false;
    }

    pub fn persist(&mut self, next: AiSkillsSettings) {
        self.skills = next;
    }

    pub fn note_save_failed(&mut self) {
        self.error = Some(t("settings.ai.skills.loadError").to_owned());
    }

    pub fn toggle_selected(&mut self, id: &str, checked: bool) -> AiSkillsSettings {
        let mut selected = self.skills.selected.clone();
        if checked {
            if !selected.iter().any(|current| current == id) {
                selected.push(id.to_owned());
            }
        } else {
            selected.retain(|current| current != id);
        }
        let mut next = self.skills.clone();
        next.selected = selected;
        next
    }

    pub fn skill_checked(&self, id: &str) -> bool {
        self.skills.auto_use || self.skills.selected.iter().any(|current| current == id)
    }

    pub fn directory_settings(&self) -> AiSkillsSettings {
        let mut next = self.skills.clone();
        let trimmed = self.custom_dir.text.trim().to_owned();
        next.custom_dir = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        next
    }
}

pub fn normalize_ai_skills_settings(skills: Option<&AiSkillsSettings>) -> AiSkillsSettings {
    match skills {
        Some(skills) => AiSkillsSettings {
            enabled: skills.enabled,
            auto_use: skills.auto_use,
            custom_dir: skills.custom_dir.clone(),
            selected: {
                let mut seen: Vec<String> = Vec::new();
                for id in &skills.selected {
                    if !seen.iter().any(|current| current == id) {
                        seen.push(id.clone());
                    }
                }
                seen
            },
        },
        None => DEFAULT_AI_SKILLS_SETTINGS,
    }
}

pub struct SkillsSection<'a, S: 'static> {
    state: &'a SkillsSectionState,
    dark: bool,
    custom_dir_edit: Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>,
    on_browse: Option<Rc<dyn Fn(&mut S, &mut rune::Tx)>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SkillsSection<'_, S> {
        on_set_enabled(&mut S, bool);
        on_set_auto_use(&mut S, bool);
        on_toggle_skill(&mut S, String);
        on_save_directory(&mut S);
        on_refresh(&mut S);
    }
}

impl<'a, S: 'static> SkillsSection<'a, S> {
    pub fn new(
        state: &'a SkillsSectionState,
        dark: bool,
        custom_dir_edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            state,
            dark,
            custom_dir_edit: Rc::new(custom_dir_edit),
            callbacks: Default::default(),
            on_browse: None,
        }
    }

    crate::ui::tx_callbacks! {
        on_browse()
        pub on_browse_tx;
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let state = self.state;
        let mut panel = layout::stack("ai-skills-section", 12.0)
            .pt(16.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted.alpha(0.6));

        panel = panel.child(section_title(
            k,
            layer,
            "ai-skills-title".to_owned(),
            t("settings.ai.skills.title"),
            Some(t("settings.ai.skills.description")),
        ));

        panel = panel.child(
            k.muted_text(t("settings.ai.skills.cliInstallHint").to_owned(), TEXT_11)
                .key("ai-skills-cli-hint"),
        );

        for (spec, callback) in [
            (
                ToggleRowSpec::new(
                    "ai-skills-enabled",
                    t("settings.ai.skills.enabled"),
                    state.skills.enabled,
                )
                .hint(t("settings.ai.skills.enabledHint")),
                &self.callbacks.on_set_enabled,
            ),
            (
                ToggleRowSpec::new(
                    "ai-skills-auto-use",
                    t("settings.ai.skills.autoUse"),
                    state.skills.auto_use,
                )
                .hint(t("settings.ai.skills.autoUseHint")),
                &self.callbacks.on_set_auto_use,
            ),
        ] {
            panel.push_some(callback.as_ref(), |change| {
                toggle_row(k, layer, spec, Rc::clone(change))
            });
        }

        let mut dir_block = layout::stack("ai-skills-dir-block", 6.0);
        dir_block = dir_block
            .child(k.base_text(t("settings.ai.skills.customDir").to_owned(), TEXT_XS_MEDIUM));
        let lens = Rc::clone(&self.custom_dir_edit);
        let mut dir_row = layout::aligned_row("ai-skills-dir-row", 8.0);
        let browse = self.on_browse.clone();
        let mut path = PathInput::new("ai-skills-dir", &state.custom_dir)
            .height(40.0)
            .placeholder("~/.agents/skills")
            .on_browse_tx(move |s: &mut S, tx| {
                if let Some(browse) = &browse {
                    browse(s, tx);
                }
            });
        path = path.on_edit(move |s: &mut S| lens(s));
        dir_row = dir_row.child(path.build(self.dark).flex_width());

        let save =
            crate::ui::button::regular(t("settings.ai.skills.saveDir"), ButtonVariant::Outline)
                .on_optional_press(&self.callbacks.on_save_directory);
        dir_row = dir_row.child(save.build_keyed(k, "ai-skills-save-dir").shrink());

        let refresh = crate::ui::button::regular("", ButtonVariant::Ghost)
            .icon(&ICON_REFRESH)
            .help(t("settings.ai.skills.refresh"))
            .on_optional_press(&self.callbacks.on_refresh);
        dir_row = dir_row.child(
            refresh
                .build_keyed(k, "ai-skills-refresh")
                .size(36.0, 36.0)
                .shrink(),
        );
        dir_block = dir_block.child(dir_row);
        dir_block = dir_block
            .child(k.muted_text(t("settings.ai.skills.customDirHint").to_owned(), TEXT_11));
        panel = panel.child(dir_block);

        if let Some(error) = &state.error {
            panel = panel.child(k.error_text(error.clone(), TEXT_XS).key("ai-skills-error"));
        }

        panel.push_if(state.skills.enabled && !state.skills.auto_use, || {
            k.muted_text(t("settings.ai.skills.selectHint").to_owned(), TEXT_11)
                .key("ai-skills-selection-hint")
        });

        if !state.skills.enabled {
            panel = panel.child(
                k.muted_text(t("settings.ai.skills.disabledHint").to_owned(), TEXT_XS)
                    .key("ai-skills-disabled"),
            );
        } else if state.loading {
            panel = panel.child(
                k.muted_text(t("settings.ai.skills.loading").to_owned(), TEXT_XS)
                    .key("ai-skills-loading"),
            );
        } else if state.listing.is_empty() {
            panel = panel.child(
                k.muted_text(t("settings.ai.skills.empty").to_owned(), TEXT_XS)
                    .key("ai-skills-empty"),
            );
        } else {
            let mut list = layout::full_column("ai-skills-list")
                .radius(12.0)
                .border(1.0, k.c.border_muted)
                .fill(k.c.surface_base);
            for skill in &state.listing {
                list = list.child(self.skill_row(k, layer, skill));
            }
            panel = panel.child(list);
        }

        panel = panel.child(
            layout::aligned_row("ai-skills-default-dir", 4.0)
                .child(icon(&crate::icons::ICON_FOLDER_OPEN, 12.0))
                .child(k.muted_text(t("settings.ai.skills.defaultDir").to_owned(), TEXT_11)),
        );

        panel
    }

    fn skill_row(&self, k: &Kit, _layer: &mut Vec<El>, skill: &AiSkillSummary) -> El {
        let checked = self.state.skill_checked(&skill.id);
        let mut body = layout::stack(format!("ai-skills-row-{}", skill.id), 4.0)
            .px(12.0)
            .py(8.0);

        let mut head =
            layout::aligned_row(format!("ai-skills-row-head-{}", skill.id), 8.0).justify_between();

        let mut label =
            layout::control_group(format!("ai-skills-row-label-{}", skill.id), 8.0).min_w(0.0);
        let mut checkbox = Checkbox::new(format!("ai-skills-select-{}", skill.id), checked)
            .label(format!(
                "{} {}",
                t("settings.ai.skills.selectSkill"),
                skill.name
            ))
            .disabled(self.state.skills.auto_use);
        if !self.state.skills.auto_use {
            if let Some(on_toggle_skill) = &self.callbacks.on_toggle_skill {
                let on_toggle_skill = Rc::clone(on_toggle_skill);
                let id = skill.id.clone();
                checkbox = checkbox.on_toggle(move |s: &mut S| on_toggle_skill(s, id.clone()));
            }
        }
        label = label.child(checkbox.build(k));
        label = label.child(k.base_text(skill.name.clone(), TEXT_SM_MEDIUM));
        head = head.child(label);

        head = head.child(
            row()
                .key(format!("ai-skills-row-source-{}", skill.id))
                .shrink()
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(k.c.surface_weak)
                .child(k.muted_text(
                    format!(
                        "{} · {}",
                        match skill.source {
                            AiSkillSource::Custom => t("settings.ai.skills.sourceCustom"),
                            AiSkillSource::User => t("settings.ai.skills.sourceUser"),
                        },
                        skill.path,
                    ),
                    TEXT_10,
                )),
        );
        body = body.child(head);

        if !skill.description.is_empty() {
            body = body.child(k.muted_text(skill.description.clone(), TEXT_XS));
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_backfills_and_dedups() {
        assert_eq!(
            normalize_ai_skills_settings(None),
            DEFAULT_AI_SKILLS_SETTINGS
        );
        let raw = AiSkillsSettings {
            enabled: true,
            custom_dir: Some("/skills".to_owned()),
            auto_use: false,
            selected: vec!["a".to_owned(), "a".to_owned(), "b".to_owned()],
        };
        let normalized = normalize_ai_skills_settings(Some(&raw));
        assert_eq!(normalized.selected, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn the_refresh_refires_on_enabled_changes() {
        let mut state = SkillsSectionState::new(None);
        assert!(state.refresh_due());
        assert!(!state.refresh_due(), "not due again until enabled changes");
        state.skills.enabled = true;
        assert!(state.refresh_due());
        assert!(!state.refresh_due());
    }

    #[test]
    fn a_disabled_panel_clears_without_reading() {
        let mut state = SkillsSectionState::new(None);
        state.listing = vec![AiSkillSummary {
            id: "s".to_owned(),
            name: "S".to_owned(),
            description: String::new(),
            source: AiSkillSource::User,
            path: "~".to_owned(),
            version: None,
        }];
        assert!(!state.begin_refresh(), "no read while disabled");
        assert!(state.listing.is_empty());
        state.skills.enabled = true;
        assert!(state.begin_refresh());
        assert!(state.loading);
        assert!(state.error.is_none());
    }

    #[test]
    fn the_read_answers_listing_or_error() {
        let mut state = SkillsSectionState::new(None);
        state.skills.enabled = true;
        state.begin_refresh();
        state.note_listing(vec![]);
        assert!(!state.loading);
        assert!(state.listing.is_empty());
        state.begin_refresh();
        state.note_refresh_error("boom");
        assert_eq!(state.error.as_deref(), Some("boom"));
        assert!(!state.loading);
    }

    #[test]
    fn persist_is_optimistic_without_revert() {
        let mut state = SkillsSectionState::new(None);
        let mut next = state.skills.clone();
        next.enabled = true;
        state.persist(next.clone());
        assert!(state.skills.enabled);
        state.note_save_failed();
        assert!(state.skills.enabled, "no revert — the React shape");
        assert!(state.error.is_some());
    }

    #[test]
    fn selection_toggles_dedup_and_remove() {
        let mut state = SkillsSectionState::new(None);
        let next = state.toggle_selected("a", true);
        assert_eq!(next.selected, vec!["a".to_owned()]);
        state.persist(next);
        let next = state.toggle_selected("a", true);
        assert_eq!(next.selected, vec!["a".to_owned()], "the set dedups");
        state.persist(next);
        let next = state.toggle_selected("a", false);
        assert!(next.selected.is_empty());
    }

    #[test]
    fn auto_use_checks_every_skill() {
        let mut state = SkillsSectionState::new(None);
        assert!(!state.skill_checked("any"));
        state.skills.auto_use = true;
        assert!(state.skill_checked("any"), "auto-use owns every selection");
        state.skills.auto_use = false;
        let selected = state.toggle_selected("any", true);
        state.persist(selected);
        assert!(state.skill_checked("any"), "an explicit selection checks");
    }

    #[test]
    fn the_directory_trims_to_null() {
        let mut state = SkillsSectionState::new(None);
        state.custom_dir = TextEdit::new("  /my/skills  ".to_owned());
        assert_eq!(
            state.directory_settings().custom_dir.as_deref(),
            Some("/my/skills")
        );
        state.custom_dir = TextEdit::new("   ".to_owned());
        assert_eq!(state.directory_settings().custom_dir, None);
    }
}
