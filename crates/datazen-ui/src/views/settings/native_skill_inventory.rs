//! Native host wiring for the shared React-port SkillsSection.
use super::{owns_model_settings, AppState, El};
use crate::views::skills_section::{SkillsSection, SkillsSectionState};
use datazen_ui_api::{AiSkillSummary, AiSkillsSettings};
use rune::{TextEdit, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Panel {
    epoch: Option<u64>,
    sequence: u64,
    section: Option<SkillsSectionState>,
    pending: Option<Receiver<Result<Vec<AiSkillSummary>, ()>>>,
}

impl Panel {
    pub(super) fn sync_settings(&mut self, settings: Option<&AiSkillsSettings>) {
        if let Some(section) = &mut self.section {
            section.resync(settings);
        }
    }
}

fn active(s: &AppState) -> bool {
    owns_model_settings(s)
        && s.desktop.supports_native_skill_inventory()
        && s.native_ai_profiles.settings.is_some()
}

impl AppState {
    pub(crate) fn retire_native_skill_inventory(&mut self) -> bool {
        let panel = &mut self.native_ai_profiles.skills;
        if panel.epoch.take().is_none() {
            return false;
        }
        panel.section = None;
        panel.pending = None;
        true
    }

    pub(crate) fn poll_native_skill_inventory(&mut self, tx: &mut Tx) -> bool {
        if !active(self) {
            return self.retire_native_skill_inventory();
        }
        let Some(settings) = self.native_ai_profiles.settings.as_ref() else {
            return self.retire_native_skill_inventory();
        };
        let panel = &mut self.native_ai_profiles.skills;
        if panel.epoch.is_none() {
            let Some(epoch) = panel.sequence.checked_add(1) else {
                return false;
            };
            panel.sequence = epoch;
            panel.epoch = Some(epoch);
            panel.section = Some(SkillsSectionState::new(settings.skills.as_ref()));
            return true;
        }
        if let Some(receiver) = &panel.pending {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => {
                    tx.wake_after(std::time::Duration::from_millis(50));
                    return false;
                }
                Err(TryRecvError::Disconnected) => {
                    panel.pending = None;
                    if let Some(section) = &mut panel.section {
                        section.note_refresh_error(&crate::i18n::t("settings.ai.skills.loadError"));
                    }
                    return true;
                }
                Ok(Err(())) => {
                    panel.pending = None;
                    if let Some(section) = &mut panel.section {
                        section.note_refresh_error(&crate::i18n::t("settings.ai.skills.loadError"));
                    }
                    return true;
                }
                Ok(Ok(rows)) => {
                    panel.pending = None;
                    if let Some(section) = &mut panel.section {
                        section.note_listing(rows);
                    }
                    return true;
                }
            }
        }
        let due = panel
            .section
            .as_mut()
            .is_some_and(SkillsSectionState::refresh_due);
        if due {
            begin_refresh(self);
            return true;
        }
        false
    }
}

fn persist(s: &mut AppState, next: AiSkillsSettings) {
    if !active(s) {
        return;
    }
    let Some(expected_skills) = s
        .native_ai_profiles
        .settings
        .as_ref()
        .map(|settings| settings.skills.clone())
    else {
        return;
    };
    if let Some(section) = &mut s.native_ai_profiles.skills.section {
        section.persist(next.clone());
    }
    let saved = s.edit_native_ai_profiles(
        datazen_ui_api::native_ai_profiles::NativeAiProfileEdit::SaveSkills {
            expected_skills,
            skills: next,
        },
    );
    if !saved {
        if let Some(section) = &mut s.native_ai_profiles.skills.section {
            section.note_save_failed();
        }
    }
}

fn begin_refresh(s: &mut AppState) {
    if !active(s) {
        return;
    }
    let settings = {
        let panel = &mut s.native_ai_profiles.skills;
        if panel.pending.is_some() {
            return;
        }
        let Some(section) = &mut panel.section else {
            return;
        };
        if !section.begin_refresh() {
            return;
        }
        section.skills.clone()
    };
    let pending = s.desktop.begin_native_skill_inventory(settings);
    let Some(pending) = pending else {
        if let Some(section) = &mut s.native_ai_profiles.skills.section {
            section.note_refresh_error(&crate::i18n::t("settings.ai.skills.loadError"));
        }
        return;
    };
    s.native_ai_profiles.skills.pending = Some(pending);
}

fn custom_dir_edit(s: &mut AppState) -> &mut TextEdit {
    let ui = &mut s.native_ai_profiles;
    if let Some(section) = &mut ui.skills.section {
        return &mut section.custom_dir;
    }
    ui.unmounted_skills_dir
        .get_or_insert_with(|| TextEdit::new(String::new()))
}

pub(super) fn view(s: &AppState, dark: bool, layer: &mut Vec<El>) -> Option<El> {
    if !active(s) {
        return None;
    }
    let panel = &s.native_ai_profiles.skills;
    let epoch = panel.epoch?;
    let section = panel.section.as_ref()?;
    Some(
        SkillsSection::new(section, dark, custom_dir_edit)
            .on_set_enabled(|s, enabled| {
                let Some(section) = &s.native_ai_profiles.skills.section else {
                    return;
                };
                let mut next = section.skills.clone();
                next.enabled = enabled;
                persist(s, next);
            })
            .on_set_auto_use(|s, auto_use| {
                let Some(section) = &s.native_ai_profiles.skills.section else {
                    return;
                };
                let mut next = section.skills.clone();
                next.auto_use = auto_use;
                persist(s, next);
            })
            .on_toggle_skill(|s, id| {
                let Some(section) = &s.native_ai_profiles.skills.section else {
                    return;
                };
                let mut state = section.clone();
                let next = state.toggle_selected(&id, !state.skill_checked(&id));
                persist(s, next);
            })
            .on_save_directory(|s| {
                let Some(section) = &s.native_ai_profiles.skills.section else {
                    return;
                };
                let next = section.directory_settings();
                persist(s, next);
                begin_refresh(s);
            })
            .on_refresh(begin_refresh)
            .on_browse_tx(move |s, tx| {
                if !active(s) || s.native_ai_profiles.skills.epoch != Some(epoch) {
                    return;
                }
                tx.open_folder(
                    rune::FileDialogOptions {
                        title: crate::i18n::t("settings.ai.skills.customDir").to_owned(),
                        ..Default::default()
                    },
                    move |s: &mut AppState, outcome, _tx| {
                        if !active(s) || s.native_ai_profiles.skills.epoch != Some(epoch) {
                            return;
                        }
                        match outcome {
                            Ok(Some(path)) => {
                                if let Some(section) = &mut s.native_ai_profiles.skills.section {
                                    section.custom_dir =
                                        TextEdit::new(path.to_string_lossy().into_owned());
                                }
                            }
                            Err(_) => {
                                if let Some(section) = &mut s.native_ai_profiles.skills.section {
                                    section.note_refresh_error(&crate::i18n::t(
                                        "settings.ai.skills.loadError",
                                    ));
                                }
                            }
                            Ok(None) => {}
                        }
                    },
                );
            })
            .build(&crate::ui::kit::kit(dark), layer),
    )
}
