use super::*;

fn secret() -> CsrfSecret {
    CsrfSecret::new(b"test-server-secret-32-bytes-minimum!!".to_vec()).expect("secret")
}

#[test]
fn minted_tokens_are_two_base64url_parts_and_verify_round_trips() {
    let secret = secret();
    let token = mint(&secret, "session-1").expect("mint");
    let (random, mac) = token.split_once('.').expect("two parts");
    assert_eq!(random.len(), 43, "32 random bytes → 43 base64url chars");
    assert_eq!(mac.len(), 43, "HMAC-SHA256 → 43 base64url chars");
    assert!(
        token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_'),
        "token must be base64url + separator: {token}"
    );
    assert_eq!(
        verify(&secret, "session-1", &token, &token, true),
        Ok(()),
        "cookie 与 header 提交同一令牌且会话存活 → 通过"
    );
}

#[test]
fn each_mint_is_fresh() {
    let secret = secret();
    assert_ne!(
        mint(&secret, "session-1").expect("mint"),
        mint(&secret, "session-1").expect("mint"),
        "random 分量必须每次铸造都新鲜（防重放同值）"
    );
}

#[test]
fn double_submit_random_mismatch_is_rejected() {
    let secret = secret();
    let cookie_token = mint(&secret, "session-1").expect("mint");
    let header_token = mint(&secret, "session-1").expect("mint");
    assert_eq!(
        verify(&secret, "session-1", &cookie_token, &header_token, true),
        Err(CsrfRejection::RandomMismatch),
        "两半边 random 不同 → 双提交失败"
    );
}

#[test]
fn the_hmac_binds_the_login_session_id() {
    let secret = secret();
    let token = mint(&secret, "session-1").expect("mint");
    // 同一令牌在另一个会话 id 下验证必失败（§5.1 校验项 2：换会话即失效）。
    assert_eq!(
        verify(&secret, "session-2", &token, &token, true),
        Err(CsrfRejection::MacMismatch),
    );
}

#[test]
fn a_rotated_secret_rejects_old_tokens() {
    let old = secret();
    let rotated = CsrfSecret::new(b"rotated-server-secret-32-bytes-min!".to_vec()).expect("secret");
    let token = mint(&old, "session-1").expect("mint");
    assert_eq!(
        verify(&rotated, "session-1", &token, &token, true),
        Err(CsrfRejection::MacMismatch),
        "密钥轮换后旧令牌即失效"
    );
}

#[test]
fn tampered_and_malformed_tokens_are_rejected() {
    let secret = secret();
    let token = mint(&secret, "session-1").expect("mint");
    let (random, mac) = token.split_once('.').expect("two parts");

    // 篡改 mac（长度/字符集不变，只换首位——仍是合法 base64url，只是签名不再匹配）。
    let tampered_mac = if mac.starts_with('A') {
        format!("B{}", &mac[1..])
    } else {
        format!("A{}", &mac[1..])
    };
    let tampered = format!("{random}.{tampered_mac}");
    assert_eq!(
        verify(&secret, "session-1", &tampered, &tampered, true),
        Err(CsrfRejection::MacMismatch),
    );
    // 篡改 random（结构在、签名不再匹配）。
    let flipped = if random.starts_with('A') {
        format!("B{}.{mac}", &random[1..])
    } else {
        format!("A{}.{mac}", &random[1..])
    };
    assert_eq!(
        verify(&secret, "session-1", &flipped, &flipped, true),
        Err(CsrfRejection::MacMismatch),
    );
    // 结构破坏：无分隔符 / 空 random / mac 不可解码。
    assert_eq!(
        verify(&secret, "session-1", "no-separator", "no-separator", true),
        Err(CsrfRejection::Malformed),
    );
    assert_eq!(
        verify(&secret, "session-1", ".mac", ".mac", true),
        Err(CsrfRejection::Malformed),
    );
    assert_eq!(
        verify(
            &secret,
            "session-1",
            &format!("{random}.%%%"),
            &format!("{random}.%%%"),
            true
        ),
        Err(CsrfRejection::Malformed),
    );
}

/// §5.1 校验项 3：会话撤销即拒绝（纯函数参数；组合语义由 L2→L4 层序
/// 与探针测试共同钉住）。
#[test]
fn an_inactive_session_is_rejected_regardless_of_the_token() {
    let secret = secret();
    let token = mint(&secret, "session-1").expect("mint");
    assert_eq!(
        verify(&secret, "session-1", &token, &token, false),
        Err(CsrfRejection::SessionInactive),
    );
}

#[test]
fn an_empty_secret_is_rejected_at_construction() {
    assert!(CsrfSecret::new(Vec::new()).is_err());
}

#[test]
fn the_secret_debug_output_is_redacted() {
    let rendered = format!("{:?}", secret());
    assert_eq!(rendered, "CsrfSecret(<redacted>)");
}
