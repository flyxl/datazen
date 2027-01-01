//! Bounded, summary-only inventory for the Native AI Skills settings panel.
//! Skill body reads remain behind the Agent's explicit use-skill tool.

use datazen_ui_api::{AiSkillSource, AiSkillSummary, AiSkillsSettings};
use std::path::PathBuf;

#[cfg(any(feature = "native-settings-skill-inventory", target_os = "macos"))]
pub(crate) fn begin(
    settings: AiSkillsSettings,
) -> Option<std::sync::mpsc::Receiver<Result<Vec<AiSkillSummary>, ()>>> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    begin_with_home(settings, home)
}

fn begin_with_home(
    settings: AiSkillsSettings,
    home: Option<PathBuf>,
) -> Option<std::sync::mpsc::Receiver<Result<Vec<AiSkillSummary>, ()>>> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let slot = Slot;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("skill-inventory".into())
        .spawn(move || {
            let _slot = slot;
            let catalog_settings = datazen::ai::AiSkillsSettings {
                enabled: settings.enabled,
                custom_dir: settings.custom_dir,
                auto_use: settings.auto_use,
                selected: settings.selected,
            };
            let catalog =
                datazen::ai::skills::SkillCatalog::from_settings_and_home(&catalog_settings, home);
            let rows = catalog
                .list_all()
                .into_iter()
                .map(|skill| AiSkillSummary {
                    id: skill.id,
                    name: skill.name,
                    description: skill.description,
                    source: match skill.source {
                        datazen::ai::skills::SkillSource::User => AiSkillSource::User,
                        datazen::ai::skills::SkillSource::Custom => AiSkillSource::Custom,
                    },
                    path: skill.path,
                    version: skill.version,
                })
                .collect();
            drop(_slot);
            let _ = tx.send(Ok(rows));
        })
        .ok()?;
    Some(rx)
}

#[cfg(test)]
mod tests;
