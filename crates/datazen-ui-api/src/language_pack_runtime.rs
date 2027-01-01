use std::collections::{BTreeMap, BTreeSet};

pub const BUILTIN_LOCALES: [&str; 2] = ["en", "zh-CN"];

pub fn is_builtin_locale(locale: &str) -> bool {
    BUILTIN_LOCALES.iter().any(|builtin| *builtin == locale)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguagePackMessages {
    pub code: String,
    pub label: String,
    pub messages: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguagePackRuntime {
    pub registered: BTreeSet<String>,
    pub registered_calls: Vec<LanguagePackMessages>,
    pub unregistered_translations: Vec<String>,
    pub unregistered_locales: Vec<String>,
}

pub struct LanguagePackDeps {
    pub read_language_pack: Box<dyn Fn(&str) -> Result<LanguagePackMessages, String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnsureOutcome {
    Empty,
    Builtin,
    AlreadyRegistered,
    ReadFailed,
    Registered,
}

pub fn ensure_language_pack_messages(
    locale: &str,
    runtime: &mut LanguagePackRuntime,
    deps: &LanguagePackDeps,
) -> EnsureOutcome {
    if locale.is_empty() || is_builtin_locale(locale) || runtime.registered.contains(locale) {
        if locale.is_empty() {
            return EnsureOutcome::Empty;
        }
        if is_builtin_locale(locale) {
            return EnsureOutcome::Builtin;
        }
        return EnsureOutcome::AlreadyRegistered;
    }
    let pack = match (deps.read_language_pack)(locale) {
        Ok(pack) => pack,
        Err(_) => return EnsureOutcome::ReadFailed,
    };
    runtime.registered_calls.push(pack.clone());
    runtime.registered.insert(pack.code.clone());
    EnsureOutcome::Registered
}

pub fn unload_language_pack(code: &str, runtime: &mut LanguagePackRuntime) {
    runtime.unregistered_translations.push(code.to_owned());
    runtime.unregistered_locales.push(code.to_owned());
    runtime.registered.remove(code);
}

pub fn reset_language_pack_runtime_for_tests(runtime: &mut LanguagePackRuntime) {
    runtime.registered.clear();
}

#[cfg(test)]
mod tests;
