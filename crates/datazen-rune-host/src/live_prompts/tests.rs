use super::*;

#[test]
fn real_overrides_reopen_as_multiline_and_reset_in_the_exact_scope() {
    let dir = tempfile::tempdir().unwrap();
    let registry = super::super::host_registry();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let call = |driver: &str, change| {
        rt.block_on(run(
            dir.path(),
            &registry,
            NativePromptRequest {
                driver: driver.into(),
                change,
            },
        ))
    };
    let scenario = PromptScenario::Nl2sql;
    let default = call("*", NativePromptChange::List).unwrap();
    assert_eq!(default.prompts.len(), 10);
    assert!(!default.prompts[0].system.is_empty());
    assert!(!dir.path().join("prompt_overrides.json").exists());
    let global = "custom\n第二行";
    let saved = call(
        "*",
        NativePromptChange::Save {
            scenario,
            system: global.into(),
        },
    )
    .unwrap();
    assert_eq!(saved.resettable, [scenario]);
    let inherited = call("sqlite", NativePromptChange::List).unwrap();
    let p = inherited
        .prompts
        .iter()
        .find(|p| p.scenario == scenario)
        .unwrap();
    assert_eq!((p.source, p.system.as_str()), (PromptSource::User, global));
    assert!(inherited.resettable.is_empty());
    assert!(call("sqlite", NativePromptChange::Reset { scenario }).is_err());
    let local = call(
        "sqlite",
        NativePromptChange::Save {
            scenario,
            system: "specific".into(),
        },
    )
    .unwrap();
    assert_eq!(local.resettable, [scenario]);
    let reset = call("sqlite", NativePromptChange::Reset { scenario }).unwrap();
    assert!(reset.resettable.is_empty());
    assert_eq!(
        reset
            .prompts
            .iter()
            .find(|p| p.scenario == scenario)
            .unwrap()
            .system,
        global
    );
    let reverted = call("*", NativePromptChange::Reset { scenario }).unwrap();
    assert!(reverted.resettable.is_empty());
    assert_eq!(reverted.prompts, default.prompts);
}

#[test]
fn unreadable_overrides_are_not_replaced_and_unsupported_scope_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("prompt_overrides.json");
    std::fs::write(&file, b"{broken").unwrap();
    let registry = super::super::host_registry();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for driver in ["*", "unregistered-fixture"] {
        assert_eq!(
            rt.block_on(run(
                dir.path(),
                &registry,
                NativePromptRequest {
                    driver: driver.into(),
                    change: NativePromptChange::Save {
                        scenario: PromptScenario::Nl2sql,
                        system: "new".into(),
                    },
                }
            )),
            Err(UNAVAILABLE.into())
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"{broken");
}

#[test]
fn prompt_scenarios_and_projection_match_the_previous_wire_contract() {
    for &core in CoreScenario::all() {
        let json = serde_json::to_value(core).unwrap();
        let ui: PromptScenario = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(ui_scenario(core), ui);
        assert_eq!(core_scenario(ui), core);
        assert_eq!(serde_json::to_value(ui).unwrap(), json);
        for source in [CoreSource::Default, CoreSource::Driver, CoreSource::User] {
            for (system, default_system) in [("", ""), ("测试\n α", "Default 👩‍💻")] {
                let previous = CorePromptInfo {
                    scenario: core,
                    label: core.label().to_owned(),
                    source,
                    system: system.to_owned(),
                    default_system: default_system.to_owned(),
                };
                let expected: PromptInfo =
                    serde_json::from_value(serde_json::to_value(&previous).unwrap()).unwrap();
                let system_ptr = previous.system.as_ptr();
                let default_system_ptr = previous.default_system.as_ptr();
                let label_ptr = previous.label.as_ptr();
                let projected = ui_prompt(previous);
                assert_eq!(projected, expected);
                assert_eq!(projected.system.as_ptr(), system_ptr);
                assert_eq!(projected.default_system.as_ptr(), default_system_ptr);
                assert_eq!(projected.label.as_ptr(), label_ptr);
                assert_eq!(
                    serde_json::to_vec(&projected).unwrap(),
                    serde_json::to_vec(&expected).unwrap()
                );
            }
        }
    }
}
