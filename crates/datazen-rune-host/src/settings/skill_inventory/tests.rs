use super::*;
use std::sync::Mutex;
use std::time::Duration;

// The production worker is intentionally single-flight. Keep these fixtures
// from racing each other for that slot under Rust's parallel test runner.
static INVENTORY_TEST_LOCK: Mutex<()> = Mutex::new(());

fn settings(custom_dir: Option<String>) -> AiSkillsSettings {
    AiSkillsSettings {
        enabled: true,
        custom_dir,
        auto_use: false,
        selected: vec!["user:from-home".into()],
    }
}

#[test]
fn inventory_returns_only_safe_summaries_from_enabled_roots() {
    let _guard = INVENTORY_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let user_skill = home.join(".agents/skills/from-home");
    let custom = temp.path().join("custom");
    let custom_skill = custom.join("from-custom");
    std::fs::create_dir_all(&user_skill).unwrap();
    std::fs::create_dir_all(&custom_skill).unwrap();
    std::fs::write(
        user_skill.join("SKILL.md"),
        "---\nname: User-Skill\ndescription: Synthetic user skill\n---\nprivate body marker\n",
    )
    .unwrap();
    std::fs::write(
        custom_skill.join("SKILL.md"),
        "---\nname: Custom-Skill\n---\nprivate custom body marker\n",
    )
    .unwrap();

    let receiver = begin_with_home(
        settings(Some(custom.to_string_lossy().into_owned())),
        Some(home),
    )
    .unwrap();
    let rows = receiver
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert_eq!(rows.len(), 2);
    let user = rows.iter().find(|row| row.id == "user:from-home").unwrap();
    assert_eq!(user.source, AiSkillSource::User);
    let custom = rows
        .iter()
        .find(|row| row.id == "custom:from-custom")
        .unwrap();
    assert_eq!(custom.source, AiSkillSource::Custom);
    let serialized = serde_json::to_string(&rows).unwrap();
    assert!(!serialized.contains("private body marker"));
    assert!(!serialized.contains(temp.path().to_string_lossy().as_ref()));
}

#[test]
fn disabled_inventory_does_not_discover_user_skills() {
    let _guard = INVENTORY_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("home/.agents/skills");
    std::fs::create_dir_all(root.join("hidden")).unwrap();
    std::fs::write(root.join("hidden/SKILL.md"), "---\nname: Hidden\n---\n").unwrap();
    let mut disabled = settings(None);
    disabled.enabled = false;

    let receiver = begin_with_home(disabled, Some(temp.path().join("home"))).unwrap();
    assert!(receiver
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .unwrap()
        .is_empty());
}
