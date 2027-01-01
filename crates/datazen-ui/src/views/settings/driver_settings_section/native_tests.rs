use super::native_capabilities;
use datazen_ui_api::{
    BuiltinLanguage, NativeDriverSettingsCapability, NativeDriverSettingsChoice,
    NativeDriverSettingsContribution, NativeDriverSettingsOption,
};
use rune::{El, Env, Runtime};
use serde_json::json;

fn view(
    contributions: &Vec<NativeDriverSettingsContribution>,
    _: &mut rune::Cx<Vec<NativeDriverSettingsContribution>>,
) -> El {
    let mut layer = Vec::new();
    let body = crate::i18n::with_language(BuiltinLanguage::English, || {
        native_capabilities::<Vec<NativeDriverSettingsContribution>>(
            contributions,
            &[],
            None,
            None,
            false,
            |_: &mut Vec<NativeDriverSettingsContribution>, _, _, _| {},
            |_: &mut Vec<NativeDriverSettingsContribution>, _, _, _| {},
            |_: &mut Vec<NativeDriverSettingsContribution>, _| {},
            |_: &mut Vec<NativeDriverSettingsContribution>| {},
            &mut layer,
        )
    });
    layer
        .into_iter()
        .fold(body, |body, overlay| body.child(overlay))
}

fn scene(
    contributions: Vec<NativeDriverSettingsContribution>,
) -> Runtime<Vec<NativeDriverSettingsContribution>> {
    let mut runtime = Runtime::new(contributions, view, (960.0, 640.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    runtime
}

#[test]
fn stock_render_without_advertised_contributions_stays_empty() {
    let runtime = scene(vec![]);
    let elements = runtime.elements();
    assert!(elements
        .iter()
        .any(|el| el.key.as_deref() == Some("driver-settings-empty")));
    assert!(!elements
        .iter()
        .any(|el| el.key.as_deref() == Some("driver-settings-list")));
}

#[test]
fn renders_supplied_descriptor_without_recognizing_driver_or_adding_controls() {
    static CAPABILITIES: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.clusterRouting",
        status_key: "settings.extensions.native.clusterRoutingDescription",
        boolean_setting_key: None,
        choice: None,
    }];
    let runtime = scene(vec![NativeDriverSettingsContribution {
        driver_id: "fixture-driver",
        label: "Fixture driver",
        entries: CAPABILITIES,
    }]);
    let elements = runtime.elements();
    let block = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("driver-settings-block-fixture-driver"))
        .unwrap();
    let descendants: Vec<_> = elements
        .iter()
        .filter(|el| el.path.starts_with(&block.path))
        .collect();
    assert!(descendants
        .iter()
        .any(|el| el.text.as_deref() == Some("How Redis Cluster connections route commands.")));
    assert!(descendants.iter().all(
        |el| !el.focusable && !matches!(el.role, "button" | "checkbox" | "switch" | "combobox")
    ));
    assert!(!elements.iter().any(|el| matches!(
        el.key.as_deref(),
        Some("driver-settings-empty" | "driver-settings-saved" | "driver-settings-block-redis")
    )));
}

#[derive(Default)]
struct ToggleState {
    enabled: bool,
}

fn toggle_view(state: &ToggleState, _: &mut rune::Cx<ToggleState>) -> El {
    static FIELDS: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.flush",
        status_key: "settings.extensions.native.flushDescription",
        boolean_setting_key: Some("allowFlush"),
        choice: None,
    }];
    static CONTRIBUTIONS: &[NativeDriverSettingsContribution] =
        &[NativeDriverSettingsContribution {
            driver_id: "redis",
            label: "Redis",
            entries: FIELDS,
        }];
    let values = vec![("redis".into(), "allowFlush".into(), json!(state.enabled))];
    let mut layer = Vec::new();
    crate::i18n::with_language(BuiltinLanguage::English, || {
        native_capabilities::<ToggleState>(
            CONTRIBUTIONS,
            &values,
            None,
            None,
            false,
            |state, _, _, enabled| state.enabled = enabled,
            |_: &mut ToggleState, _, _, _| {},
            |_: &mut ToggleState, _| {},
            |_: &mut ToggleState| {},
            &mut layer,
        )
    })
}

#[test]
fn declared_boolean_contribution_toggles_and_renders_persisted_value() {
    let mut runtime = Runtime::new(
        ToggleState::default(),
        toggle_view,
        (960.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let checkbox_key = "driver-settings-capability-redis-0-toggle";
    let checkbox = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(checkbox_key))
        .expect("the declared boolean control is rendered");
    assert_eq!(checkbox.role, "checkbox");
    assert!(runtime
        .elements()
        .iter()
        .any(|element| element.text.as_deref() == Some("Allow FLUSHDB / FLUSHALL")));
    let (x, y) = runtime
        .find(checkbox_key)
        .expect("declared Redis boolean setting is interactive");
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    assert!(runtime.state.enabled);
    assert!(runtime
        .elements()
        .iter()
        .any(|element| element.key.as_deref()
            == Some("driver-settings-capability-redis-0-toggle")
            && element.role == "checkbox"));
}

#[derive(Default)]
struct ChoiceState {
    value: String,
    open: Option<String>,
}

fn choice_view(state: &ChoiceState, _: &mut rune::Cx<ChoiceState>) -> El {
    static OPTIONS: &[NativeDriverSettingsOption] = &[
        NativeDriverSettingsOption {
            value: "auto",
            label_key: "settings.extensions.native.clusterRoutingAuto",
        },
        NativeDriverSettingsOption {
            value: "pinnedNode",
            label_key: "settings.extensions.native.clusterRoutingPinned",
        },
    ];
    static FIELDS: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.clusterRouting",
        status_key: "settings.extensions.native.clusterRoutingDescription",
        boolean_setting_key: None,
        choice: Some(NativeDriverSettingsChoice {
            setting_key: "clusterRouting",
            default_value: "auto",
            options: OPTIONS,
        }),
    }];
    static CONTRIBUTIONS: &[NativeDriverSettingsContribution] =
        &[NativeDriverSettingsContribution {
            driver_id: "redis",
            label: "Redis",
            entries: FIELDS,
        }];
    let values = vec![("redis".into(), "clusterRouting".into(), json!(state.value))];
    let mut layer = Vec::new();
    let body = crate::i18n::with_language(BuiltinLanguage::English, || {
        native_capabilities::<ChoiceState>(
            CONTRIBUTIONS,
            &values,
            state.open.as_deref(),
            None,
            false,
            |_: &mut ChoiceState, _, _, _| {},
            |state, _, _, value| state.value = value,
            |state, id| {
                state.open = if state.open.as_deref() == Some(&id) {
                    None
                } else {
                    Some(id)
                };
            },
            |state| state.open = None,
            &mut layer,
        )
    });
    layer
        .into_iter()
        .fold(body, |body, overlay| body.child(overlay))
}

#[test]
fn declared_choice_uses_migrated_select_and_persists_only_an_allowed_option() {
    let mut runtime = Runtime::new(
        ChoiceState {
            value: "auto".into(),
            open: None,
        },
        choice_view,
        (960.0, 640.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let trigger_key = "driver-settings-capability-redis-0-select-trigger";
    let trigger = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(trigger_key))
        .expect("the declared Redis choice uses the migrated select");
    assert_eq!(trigger.role, "combobox");
    assert!(runtime
        .elements()
        .iter()
        .any(|element| element.text.as_deref() == Some("Cluster routing")));

    let (x, y) = runtime.find(trigger_key).expect("the select can open");
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x, y);
    runtime.frame(1.0 / 60.0);
    assert_eq!(runtime.state.open.as_deref(), Some("redis/clusterRouting"));
    let pinned = runtime
        .elements()
        .into_iter()
        .find(|element| {
            element.role == "option"
                && element.label.as_deref() == Some("Pinned node — target one cluster node")
        })
        .expect("the declared second choice is rendered");
    let [x, y, _, _] = pinned.rect;
    runtime.pointer_down(x + 2.0, y + 2.0);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x + 2.0, y + 2.0);
    runtime.frame(1.0 / 60.0);
    assert_eq!(runtime.state.value, "pinnedNode");
    assert!(runtime.state.open.is_none());
}
