use super::*;
use std::cell::RefCell;
use std::rc::Rc;

fn pack(code: &str) -> LanguagePackMessages {
    let mut messages = BTreeMap::new();
    messages.insert("common.ok".to_owned(), format!("OK-{code}"));
    LanguagePackMessages {
        code: code.to_owned(),
        label: format!("Label {code}"),
        messages,
    }
}

fn deps(result: Result<LanguagePackMessages, String>) -> LanguagePackDeps {
    LanguagePackDeps {
        read_language_pack: Box::new(move |_| result.clone()),
    }
}

#[test]
fn builtin_locale_set_is_exact_and_case_sensitive() {
    assert_eq!(BUILTIN_LOCALES, ["en", "zh-CN"]);
    assert!(is_builtin_locale("en"));
    assert!(is_builtin_locale("zh-CN"));
    assert!(!is_builtin_locale("zh-cn"));
    assert!(!is_builtin_locale("ja"));
}

#[test]
fn empty_builtin_and_already_registered_locales_never_read() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let seen = reads.clone();
    let deps = LanguagePackDeps {
        read_language_pack: Box::new(move |code| {
            seen.borrow_mut().push(code.to_owned());
            Ok(pack(code))
        }),
    };
    let mut runtime = LanguagePackRuntime::default();
    assert_eq!(
        ensure_language_pack_messages("", &mut runtime, &deps),
        EnsureOutcome::Empty
    );
    assert_eq!(
        ensure_language_pack_messages("en", &mut runtime, &deps),
        EnsureOutcome::Builtin
    );
    assert_eq!(
        ensure_language_pack_messages("zh-CN", &mut runtime, &deps),
        EnsureOutcome::Builtin
    );
    runtime.registered.insert("ja".to_owned());
    assert_eq!(
        ensure_language_pack_messages("ja", &mut runtime, &deps),
        EnsureOutcome::AlreadyRegistered
    );
    assert!(reads.borrow().is_empty());
}

#[test]
fn an_installed_pack_is_registered_with_its_response_fields() {
    let mut runtime = LanguagePackRuntime::default();
    let outcome = ensure_language_pack_messages("ja", &mut runtime, &deps(Ok(pack("ja"))));
    assert_eq!(outcome, EnsureOutcome::Registered);
    assert_eq!(runtime.registered_calls, vec![pack("ja")]);
    assert!(runtime.registered.contains("ja"));
}

#[test]
fn registration_uses_the_pack_code_not_the_requested_locale() {
    let mut runtime = LanguagePackRuntime::default();
    let outcome = ensure_language_pack_messages("jp", &mut runtime, &deps(Ok(pack("ja"))));
    assert_eq!(outcome, EnsureOutcome::Registered);
    assert!(runtime.registered.contains("ja"));
    assert!(!runtime.registered.contains("jp"));
    assert_eq!(
        ensure_language_pack_messages("jp", &mut runtime, &deps(Ok(pack("ja")))),
        EnsureOutcome::Registered
    );
}

#[test]
fn a_failed_read_is_swallowed_and_registers_nothing() {
    let mut runtime = LanguagePackRuntime::default();
    let outcome =
        ensure_language_pack_messages("de", &mut runtime, &deps(Err("not installed".to_owned())));
    assert_eq!(outcome, EnsureOutcome::ReadFailed);
    assert!(runtime.registered.is_empty());
    assert!(runtime.registered_calls.is_empty());
    assert_eq!(
        ensure_language_pack_messages("de", &mut runtime, &deps(Ok(pack("de")))),
        EnsureOutcome::Registered
    );
}

#[test]
fn unload_drops_both_registries_even_for_an_unknown_code() {
    let mut runtime = LanguagePackRuntime::default();
    ensure_language_pack_messages("ja", &mut runtime, &deps(Ok(pack("ja"))));
    unload_language_pack("ja", &mut runtime);
    assert!(runtime.registered.is_empty());
    assert_eq!(runtime.unregistered_translations, vec!["ja"]);
    assert_eq!(runtime.unregistered_locales, vec!["ja"]);
    unload_language_pack("never-installed", &mut runtime);
    assert_eq!(runtime.unregistered_locales, vec!["ja", "never-installed"]);
}

#[test]
fn reset_forgets_registrations_but_keeps_past_effects() {
    let mut runtime = LanguagePackRuntime::default();
    ensure_language_pack_messages("ja", &mut runtime, &deps(Ok(pack("ja"))));
    reset_language_pack_runtime_for_tests(&mut runtime);
    assert!(runtime.registered.is_empty());
    assert_eq!(runtime.registered_calls.len(), 1);
    assert_eq!(
        ensure_language_pack_messages("ja", &mut runtime, &deps(Ok(pack("ja")))),
        EnsureOutcome::Registered
    );
}

#[test]
fn the_requested_code_is_passed_to_the_reader() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let seen = reads.clone();
    let deps = LanguagePackDeps {
        read_language_pack: Box::new(move |code| {
            seen.borrow_mut().push(code.to_owned());
            Ok(pack(code))
        }),
    };
    let mut runtime = LanguagePackRuntime::default();
    ensure_language_pack_messages("pt-BR", &mut runtime, &deps);
    assert_eq!(reads.borrow().as_slice(), &["pt-BR"]);
}
