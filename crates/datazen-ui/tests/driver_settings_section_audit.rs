//! Exercise the actual Extensions route over the admitted Native driver
//! descriptor port. The previous standalone schema/custom/saved-window
//! structs had no live caller; these tests observe real mounting, scoped
//! writes and refusal instead of assigning values to those unused structs.

use datazen_ui::{view, AppState, Section};
use datazen_ui_api::{
    BuiltinLanguage, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
    NativeDriverSettingsCapability, NativeDriverSettingsChoice, NativeDriverSettingsContribution,
    NativeDriverSettingsOption, Setting, TablePage, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{Env, Runtime};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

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
static FIELDS: &[NativeDriverSettingsCapability] = &[
    NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.flush",
        status_key: "settings.extensions.native.flushDescription",
        boolean_setting_key: Some("allowFlush"),
        choice: None,
    },
    NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.clusterRouting",
        status_key: "settings.extensions.native.clusterRoutingDescription",
        boolean_setting_key: None,
        choice: Some(NativeDriverSettingsChoice {
            setting_key: "clusterRouting",
            default_value: "auto",
            options: OPTIONS,
        }),
    },
    NativeDriverSettingsCapability {
        label_key: "settings.extensions.native.clusterRouting",
        status_key: "settings.extensions.native.clusterRoutingDescription",
        boolean_setting_key: None,
        choice: None,
    },
];
static CONTRIBUTIONS: &[NativeDriverSettingsContribution] = &[
    NativeDriverSettingsContribution {
        driver_id: "fixture-a",
        label: "Fixture A",
        entries: FIELDS,
    },
    NativeDriverSettingsContribution {
        driver_id: "fixture-b",
        label: "Fixture B",
        entries: FIELDS,
    },
];

type Values = BTreeMap<(String, String), Value>;
#[derive(Clone, Default)]
struct Fixture {
    empty: bool,
    values: Rc<RefCell<Values>>,
    writes: Rc<RefCell<Vec<(String, String, Value)>>>,
    read_failed: Rc<Cell<bool>>,
    write_failed: Rc<Cell<bool>>,
}

impl Fixture {
    fn set(&self, driver: &str, key: &str, value: Value) {
        self.values
            .borrow_mut()
            .insert((driver.into(), key.into()), value);
    }

    fn get(&self, driver: &str, key: &str) -> Option<Value> {
        self.values
            .borrow()
            .get(&(driver.into(), key.into()))
            .cloned()
    }
}

datazen_ui_api::default_desktop_ports!(Fixture, except PreferencesPort);

impl datazen_ui_api::ports::ConnectionPort for Fixture {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::PreferencesPort for Fixture {
    fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
        Ok(vec![Setting::BuiltinLanguage {
            locale: BuiltinLanguage::English,
        }])
    }

    fn native_driver_settings_contributions(&self) -> Vec<NativeDriverSettingsContribution> {
        if self.empty {
            Vec::new()
        } else {
            CONTRIBUTIONS.to_vec()
        }
    }

    fn read_native_driver_setting(&self, driver: &str, key: &str) -> Result<Option<Value>, String> {
        if self.read_failed.get() {
            return Err("fixture read refused".into());
        }
        assert!(CONTRIBUTIONS.iter().any(|entry| entry.driver_id == driver));
        assert!(matches!(key, "allowFlush" | "clusterRouting"));
        Ok(self.get(driver, key))
    }

    fn write_native_driver_setting(
        &mut self,
        driver: &str,
        key: &str,
        value: Value,
    ) -> Result<(), String> {
        assert!(CONTRIBUTIONS.iter().any(|entry| entry.driver_id == driver));
        assert!(match key {
            "allowFlush" => value.is_boolean(),
            "clusterRouting" => OPTIONS
                .iter()
                .any(|option| value.as_str() == Some(option.value)),
            _ => false,
        });
        if self.write_failed.get() {
            return Err("fixture write refused".into());
        }
        self.writes
            .borrow_mut()
            .push((driver.into(), key.into(), value.clone()));
        self.set(driver, key, value);
        Ok(())
    }
}

impl datazen_ui_api::ports::TablePort for Fixture {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for Fixture {}

fn runtime(fixture: Fixture) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.desktop = Box::new(fixture);
    state.active = Section::Settings;
    state.set_settings_section("extensions");
    let mut runtime = Runtime::new(state, view, (1100., 1200.), Env::new(false, 1.0));
    runtime.frame(0.0);
    settle(&mut runtime);
    runtime
}

fn settle(runtime: &mut Runtime<AppState>) {
    for _ in 0..24 {
        runtime.frame(1.0 / 60.0);
    }
}

fn has(runtime: &Runtime<AppState>, key: &str) -> bool {
    runtime
        .elements()
        .iter()
        .any(|el| !el.exiting && el.key.as_deref() == Some(key))
}

fn press_at(runtime: &mut Runtime<AppState>, x: f32, y: f32) {
    runtime.pointer_move(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_down(x, y);
    runtime.frame(1.0 / 60.0);
    runtime.pointer_up(x, y);
    settle(runtime);
}

fn press(runtime: &mut Runtime<AppState>, key: &str) {
    let (x, y) = runtime.find(key).expect("driver control is present");
    press_at(runtime, x, y);
}

fn choose(runtime: &mut Runtime<AppState>, label: &str) {
    let [x, y, w, h] = runtime
        .elements()
        .iter()
        .find(|el| !el.exiting && el.role == "option" && el.label.as_deref() == Some(label))
        .expect("admitted option exists")
        .rect;
    press_at(runtime, x + w / 2., y + h / 2.);
}

#[test]
fn mounted_cards_keep_setting_keys_scoped_to_the_declaring_driver() {
    let fixture = Fixture::default();
    fixture.set("fixture-a", "unregistered", json!("opaque"));
    fixture.set("fixture-b", "allowFlush", json!(true));
    let mut runtime = runtime(fixture.clone());

    let cards: Vec<_> = runtime
        .elements()
        .into_iter()
        .filter_map(|el| {
            let key = el.key?;
            (!el.exiting && key.starts_with("driver-settings-block-")).then_some(key)
        })
        .collect();
    assert_eq!(
        cards,
        [
            "driver-settings-block-fixture-a",
            "driver-settings-block-fixture-b"
        ]
    );
    assert!(has(
        &runtime,
        "driver-settings-capability-fixture-a-2-status"
    ));
    assert!(!has(
        &runtime,
        "driver-settings-capability-fixture-a-2-toggle"
    ));
    assert!(!has(&runtime, "driver-settings-saved"));
    assert!(
        fixture.writes.borrow().is_empty(),
        "mount never materializes a default"
    );

    press(
        &mut runtime,
        "driver-settings-capability-fixture-a-0-toggle",
    );
    assert_eq!(
        fixture.writes.borrow().as_slice(),
        &[("fixture-a".to_owned(), "allowFlush".to_owned(), json!(true)),]
    );
    assert_eq!(fixture.get("fixture-a", "allowFlush"), Some(json!(true)));
    assert_eq!(fixture.get("fixture-b", "allowFlush"), Some(json!(true)));
    assert_eq!(
        fixture.get("fixture-a", "unregistered"),
        Some(json!("opaque"))
    );
    press(
        &mut runtime,
        "driver-settings-capability-fixture-b-0-toggle",
    );
    assert_eq!(fixture.get("fixture-a", "allowFlush"), Some(json!(true)));
    assert_eq!(fixture.get("fixture-b", "allowFlush"), Some(json!(false)));
}

#[test]
fn unsupported_stored_choice_is_not_rewritten_until_an_actual_admitted_change() {
    let fixture = Fixture::default();
    fixture.set("fixture-a", "clusterRouting", json!("futureValue"));
    fixture.set("fixture-b", "clusterRouting", json!("auto"));
    let mut runtime = runtime(fixture.clone());
    let trigger = "driver-settings-capability-fixture-a-1-select-trigger";
    assert!(fixture.writes.borrow().is_empty());
    press(&mut runtime, trigger);
    choose(&mut runtime, "Auto — follow MOVED / ASK");
    assert!(
        fixture.writes.borrow().is_empty(),
        "choosing the displayed fallback is a no-op"
    );
    assert_eq!(
        fixture.get("fixture-a", "clusterRouting"),
        Some(json!("futureValue"))
    );

    press(&mut runtime, trigger);
    choose(&mut runtime, "Pinned node — target one cluster node");
    assert_eq!(
        fixture.writes.borrow().as_slice(),
        &[(
            "fixture-a".to_owned(),
            "clusterRouting".to_owned(),
            json!("pinnedNode")
        ),]
    );
    assert_eq!(
        fixture.get("fixture-a", "clusterRouting"),
        Some(json!("pinnedNode"))
    );
    assert_eq!(
        fixture.get("fixture-b", "clusterRouting"),
        Some(json!("auto"))
    );
}

#[test]
fn failed_driver_setting_read_and_write_remain_explicit() {
    let fixture = Fixture::default();
    fixture.read_failed.set(true);
    fixture.write_failed.set(true);
    let mut runtime = runtime(fixture.clone());
    let error_key = "driver-settings-error";
    assert!(has(&runtime, error_key));
    assert!(runtime
        .elements()
        .iter()
        .any(|el| !el.exiting && el.text.as_deref() == Some("fixture read refused")));
    assert!(fixture.writes.borrow().is_empty());
    fixture.read_failed.set(false);
    runtime.invalidate();
    settle(&mut runtime);
    press(
        &mut runtime,
        "driver-settings-capability-fixture-a-0-toggle",
    );
    assert!(runtime
        .elements()
        .iter()
        .any(|el| !el.exiting && el.text.as_deref() == Some("fixture write refused")));
    assert_eq!(fixture.get("fixture-a", "allowFlush"), None);
    assert!(fixture.writes.borrow().is_empty());
}

#[test]
fn empty_catalog_mounts_no_fabricated_driver_settings() {
    let runtime = runtime(Fixture {
        empty: true,
        ..Fixture::default()
    });
    assert!(has(&runtime, "driver-settings-empty"));
    assert!(!has(&runtime, "driver-settings-list"));
    assert!(!has(&runtime, "driver-settings-saved"));
}
