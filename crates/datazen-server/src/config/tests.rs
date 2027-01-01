use super::*;

#[test]
fn secret_parsing_rejects_short_and_blank_values_without_echoing_them() {
    let error = parse_secret(Some("short".into())).expect_err("short secret");
    assert!(error.to_string().contains("at least 32 characters"));
    assert!(!error.to_string().contains("short"), "错误消息不回显值原文");
    let error = parse_secret(Some("   ".into())).expect_err("blank secret");
    assert!(error.to_string().contains("must not be blank"));
}

#[test]
fn secret_parsing_falls_back_to_the_dev_default_and_marks_it() {
    let secret = parse_secret(None).expect("default");
    assert!(secret.is_dev_default());
    let secret = parse_secret(Some("x".repeat(40))).expect("injected");
    assert!(!secret.is_dev_default());
}

#[test]
fn ttl_parsing_enforces_the_sixty_second_floor_and_the_default() {
    assert_eq!(
        parse_seconds("K", None, DEFAULT_SESSION_IDLE_SECS).expect("default"),
        DEFAULT_SESSION_IDLE_SECS
    );
    assert_eq!(
        parse_seconds("K", Some("120".into()), 0).expect("override"),
        120
    );
    let error = parse_seconds("K", Some("30".into()), 0).expect_err("too small");
    assert!(error.to_string().contains("at least 60 seconds"));
    let error = parse_seconds("K", Some("soon".into()), 0).expect_err("not a number");
    assert!(error.to_string().contains("positive integer"));
}

#[test]
fn the_dev_secret_is_never_rendered_by_debug() {
    let rendered = format!("{:?}", ServerSecret::dev_default());
    assert_eq!(rendered, "ServerSecret(<redacted>)");
}

/// W8 刀4：`wapps_dir` 的解析镜像 `artifact_root`——未设 ⇒ 默认值、
/// 设置 ⇒ trim 后透传、空白 ⇒ 回落默认。
///
/// SAFETY（测试进程内一次性注入）：仓库既有 config 解析测试同款模式
/// （tests/idle_reclaimer_wiring.rs 的 t5）——lib 测试二进制内仅本
/// 测试触达 DATAZEN_SERVER_* 环境键。
#[test]
fn wapps_dir_parsing_defaults_when_unset_and_passes_through_when_set() {
    std::env::remove_var(ENV_WAPPS_DIR);
    let config = ServerConfig::from_env().expect("unset falls back to default");
    assert_eq!(config.wapps_dir, PathBuf::from(DEFAULT_WAPPS_DIR));
    assert_eq!(config.wapps_dir, PathBuf::from("data/wapps"));

    std::env::set_var(ENV_WAPPS_DIR, "/var/lib/datazen/wapps");
    let config = ServerConfig::from_env().expect("set passes through");
    assert_eq!(config.wapps_dir, PathBuf::from("/var/lib/datazen/wapps"));

    std::env::set_var(ENV_WAPPS_DIR, "   ");
    let config = ServerConfig::from_env().expect("blank falls back to default");
    assert_eq!(config.wapps_dir, PathBuf::from(DEFAULT_WAPPS_DIR));
    std::env::remove_var(ENV_WAPPS_DIR);
}
