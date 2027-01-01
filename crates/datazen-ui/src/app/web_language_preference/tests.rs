use super::*;

#[test]
fn only_a_current_verified_receipt_commits_and_noop_never_writes() {
    let mut state = LanguagePreference::default();
    assert_eq!(state.status().phase, Phase::Reading);
    assert!(state.begin_write(BuiltinLanguage::English).is_none());
    let read = state.begin_read().unwrap();
    assert!(state.begin_read().is_none());
    assert!(state.finish(read, Ok("en".into())));
    assert_eq!(state.status().observed, Some(BuiltinLanguage::English));
    assert!(state.begin_write(BuiltinLanguage::English).is_none());
    let (write, expected) = state
        .begin_write(BuiltinLanguage::SimplifiedChinese)
        .unwrap();
    assert_eq!(expected, "en");
    assert_eq!(state.status().phase, Phase::Saving);
    assert_eq!(state.status().observed, Some(BuiltinLanguage::English));
    assert!(state.begin_read().is_none());
    assert!(state.begin_write(BuiltinLanguage::English).is_none());
    assert!(!state.finish(read, Ok("zh-CN".into())));
    assert_eq!(state.status().phase, Phase::Saving);
    assert!(state.finish(write, Ok("zh-CN".into())));
    assert_eq!(
        state.status().observed,
        Some(BuiltinLanguage::SimplifiedChinese)
    );
    assert_eq!(state.status().phase, Phase::Ready);
    assert!(!state.finish(write, Ok("en".into())));
}

#[test]
fn failure_does_not_replace_actual_locale_and_requires_a_fresh_read() {
    let mut state = LanguagePreference::default();
    let read = state.begin_read().unwrap();
    assert!(state.finish(read, Ok("custom:fixture".into())));
    assert_eq!(state.status().observed, None);
    let (write, expected) = state.begin_write(BuiltinLanguage::English).unwrap();
    assert_eq!(expected, "custom:fixture");
    assert!(state.finish(write, Err("stale permission".into())));
    assert_eq!(state.status().observed, None);
    assert_eq!(state.status().phase, Phase::WriteFailed);
    assert!(state.begin_write(BuiltinLanguage::English).is_none());
    let fresh = state.begin_read().unwrap();
    assert!(state.finish(fresh, Ok("zh-CN".into())));
    let (write, expected) = state.begin_write(BuiltinLanguage::English).unwrap();
    assert_eq!(expected, "zh-CN");
    assert!(state.finish(write, Ok("zh-CN".into()))); // contradictory receipt
    assert_eq!(state.status().phase, Phase::WriteFailed);
    assert_eq!(
        state.status().observed,
        Some(BuiltinLanguage::SimplifiedChinese)
    );
    let refresh = state.begin_read().unwrap();
    assert!(state.finish(refresh, Err("offline".into())));
    assert_eq!(state.status().phase, Phase::ReadFailed);
    assert_eq!(
        state.status().observed,
        Some(BuiltinLanguage::SimplifiedChinese)
    );
}
