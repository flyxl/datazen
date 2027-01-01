use super::*;
use datazen_ui_api::native_prompts::PromptSource;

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
