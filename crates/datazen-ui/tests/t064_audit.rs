//! Privilege selector checks for parsing, duplicate labels and mounted spacing.

use datazen_ui::components::admin::{privilege_groups, PrivilegeGroup, PrivilegeSelector};
use rune::{col, Cx, El, Env, Runtime};
use serde_json::json;

const PRIV_PREFIX: &str = "privilege-selector";

fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn maybe<S>(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    maybe(rt, key).is_some()
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    maybe(rt, key).unwrap_or_else(|| panic!("{key} is laid out"))
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    maybe(rt, key).and_then(|e| e.text).unwrap_or_default()
}

// ---- PrivilegeSelector: parse rejection arms ---------------------------

#[test]
fn audit_privilege_groups_rejects_arrays_and_non_array_privileges() {
    // React's `readDatazenExtension` rejects an array `x-datazen`
    // (`typeof [] === 'object'` but `Array.isArray` is true), and
    // `privilegeGroups` skips array entries and drops a group whose
    // `privileges` is not an array.
    assert!(privilege_groups(&json!({"x-datazen": []})).is_empty());
    let groups = privilege_groups(&json!({"x-datazen": {"privilegeGroups": [
        ["SELECT"],
        {"label": "X", "privileges": "SELECT"},
        {"label": "Y", "privileges": ["USAGE"]}
    ]}}));
    assert_eq!(groups.len(), 1, "only the well-formed group survives");
    assert_eq!(groups[0].label, "Y");
    let groups = privilege_groups(&json!({"x-datazen": {"privilegeGroups": [
        {"label": null, "privileges": ["USAGE"]}
    ]}}));
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].label, "", "a null label becomes \"\"");
}

#[test]
fn audit_same_label_groups_share_a_key() {
    // React's `key={group.label || 'default'}` collides for two
    // groups with the same label; the port's `PrivilegeGroup::key`
    // collides the same way.
    let a = PrivilegeGroup::new("Tables", ["SELECT"]);
    let b = PrivilegeGroup::new("Tables", ["INSERT"]);
    assert_eq!(a.key(), b.key());
    assert_eq!(a.key(), "Tables");
}

// ---- PrivilegeSelector: mounted collision + spacing --------------------

#[derive(Default)]
struct PrivScene {
    groups: Vec<PrivilegeGroup>,
    selected: Vec<String>,
}

fn priv_view(scene: &PrivScene, _cx: &mut Cx<PrivScene>) -> El {
    col().w_full().h_full().child(
        PrivilegeSelector::<PrivScene>::new(
            scene.groups.clone(),
            |s: &PrivScene, privilege: &str| s.selected.iter().any(|n| n == privilege),
            |_s: &mut PrivScene, _privilege: String| {},
        )
        .build(scene, true),
    )
}

fn mount_priv(scene: PrivScene) -> Runtime<PrivScene> {
    let mut rt = Runtime::new(scene, priv_view, (800.0, 600.0), env(true));
    rt.frame(0.0);
    rt
}

#[test]
fn audit_same_label_groups_both_render_their_items() {
    // Two groups with the same label collide on the section key
    // (see the test above); React still renders both sections, so
    // both groups' items must be laid out here too.
    let rt = mount_priv(PrivScene {
        groups: vec![
            PrivilegeGroup::new("Tables", ["SELECT"]),
            PrivilegeGroup::new("Tables", ["INSERT"]),
        ],
        selected: vec![],
    });
    assert_eq!(
        text_of(&rt, &format!("{PRIV_PREFIX}-group-Tables-item-SELECT-name")),
        "SELECT"
    );
    assert_eq!(
        text_of(&rt, &format!("{PRIV_PREFIX}-group-Tables-item-INSERT-name")),
        "INSERT"
    );
}

#[test]
fn audit_labelled_group_spacing_is_twelve_below_and_six_above_grid() {
    // React: a labelled group has `mb-3` (12pt) below the section and
    // the label has `mb-1.5` (6pt) above the grid.
    let rt = mount_priv(PrivScene {
        groups: vec![
            PrivilegeGroup::new("Tables", ["SELECT"]),
            PrivilegeGroup::new("", ["USAGE"]),
        ],
        selected: vec![],
    });
    let section = element(&rt, &format!("{PRIV_PREFIX}-group-Tables"));
    let label = element(&rt, &format!("{PRIV_PREFIX}-group-Tables-label"));
    let grid = element(&rt, &format!("{PRIV_PREFIX}-group-Tables-grid"));
    let next = element(&rt, &format!("{PRIV_PREFIX}-group-default"));
    let grid_above = grid.rect[1] - (label.rect[1] + label.rect[3]);
    assert!(
        (grid_above - 6.0).abs() < 0.6,
        "label-to-grid gap is 6pt, got {grid_above}"
    );
    let below = next.rect[1] - (section.rect[1] + section.rect[3]);
    assert!(
        (below - 12.0).abs() < 0.6,
        "labelled-section bottom margin is 12pt, got {below}"
    );
    assert!(
        has_key(&rt, &format!("{PRIV_PREFIX}-group-default-item-USAGE-name")),
        "the unlabelled group still renders its items"
    );
}
