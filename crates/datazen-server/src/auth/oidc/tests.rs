use super::*;

#[test]
fn pkce_challenge_matches_the_rfc7636_appendix_b_vector() {
    // RFC 7636 Appendix B 的权威向量：S256 challenge 必须逐字一致。
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    // 权威向量直接钉 S256 公式（challenge = BASE64URL(SHA256(verifier))；
    // RFC 向量的 verifier 解码只有 32 字节，而本实现生成 64 字节熵的
    // verifier——公式同一条路径，不经过 pkce_pair 的随机源）。
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    // pkce_pair 产出的 challenge 与同一公式逐字一致（64 字节随机源）。
    let random = [7u8; VERIFIER_BYTES];
    let (produced_verifier, challenge) = pkce_pair(random);
    assert_eq!(
        challenge,
        URL_SAFE_NO_PAD.encode(Sha256::digest(produced_verifier.as_bytes()))
    );
}

#[test]
fn authorization_urls_carry_s256_only_and_encode_every_parameter() {
    let doc = DiscoveryDocument {
        issuer: "https://idp.example".into(),
        authorization_endpoint: "https://idp.example/authorize".into(),
        token_endpoint: "https://idp.example/token".into(),
        jwks_uri: "https://idp.example/jwks.json".into(),
    };
    let config = test_config("https://idp.example");
    let rp = OidcRelyingParty::new(
        config,
        test_store(),
        test_policy(),
        test_sessions(),
        Arc::new(SystemClock),
    )
    .expect("rp");
    let url = rp.authorization_url(&doc, "st/ate=x", "no/nce", "chal=enge");
    assert!(url.starts_with("https://idp.example/authorize?"));
    assert!(url.contains("response_type=code"));
    assert!(url.contains("code_challenge_method=S256"), "只发 S256");
    assert!(!url.contains("plain"), "禁 plain（§4.2）");
    // 非 unreserved 字节必须被编码（state/nonce/challenge 里的 = / 等）。
    assert!(url.contains("state=st%2Fate%3Dx"));
    assert!(url.contains("nonce=no%2Fnce"));
    assert!(url.contains("code_challenge=chal%3Denge"));
    assert!(url.contains("redirect_uri=https%3A%2F%2Frp.test%2Fapi%2Fv1%2Fauth%2Fcallback"));
}

#[test]
fn pending_transactions_are_consumed_exactly_once() {
    let rp = test_rp(600, 8);
    let mut inner = rp.lock_inner();
    inner.pending.insert(
        "st-1".into(),
        PendingAuthorization {
            nonce: "n".into(),
            pkce_verifier: "v".into(),
            created_at: 1_000,
        },
    );
    // 取出即焚：第二次 take 拿不到（§4.2「单次消费」）。
    assert!(inner.pending.remove("st-1").is_some());
    assert!(inner.pending.remove("st-1").is_none());
}

#[test]
fn expired_pending_transactions_are_pruned() {
    prune_pending(&mut HashMap::new(), 600, 1_000);
    let mut pending = HashMap::new();
    pending.insert(
        "fresh".into(),
        PendingAuthorization {
            nonce: String::new(),
            pkce_verifier: String::new(),
            created_at: 500,
        },
    );
    pending.insert(
        "stale".into(),
        PendingAuthorization {
            nonce: String::new(),
            pkce_verifier: String::new(),
            created_at: 399,
        },
    );
    prune_pending(&mut pending, 600, 1_000);
    // TTL 边界（含）内存活：1000-500=600 ≤ 600；399+600=999 < 1000 出界。
    assert!(pending.contains_key("fresh"));
    assert!(!pending.contains_key("stale"));
}

#[test]
fn pending_capacity_semantics_prune_first_then_count() {
    // begin_login 的容量裁决（2 槽）：先清过期再计数——过期事务让位，
    // 新事务可入；仍满则拒绝（429，见 FlowRejection::PendingTableFull）。
    let rp = test_rp(600, 2);
    let now = rp.clock.now_unix_secs();
    {
        let mut inner = rp.lock_inner();
        inner.pending.insert(
            "stale".into(),
            PendingAuthorization {
                nonce: String::new(),
                pkce_verifier: String::new(),
                created_at: now.saturating_sub(601),
            },
        );
        inner.pending.insert(
            "fresh-1".into(),
            PendingAuthorization {
                nonce: String::new(),
                pkce_verifier: String::new(),
                created_at: now,
            },
        );
        inner.pending.insert(
            "fresh-2".into(),
            PendingAuthorization {
                nonce: String::new(),
                pkce_verifier: String::new(),
                created_at: now,
            },
        );
        prune_pending(&mut inner.pending, rp.config.state_ttl.as_secs(), now);
        assert_eq!(inner.pending.len(), 2, "过期让位后恰好满容量");
    }
}

#[test]
fn cookie_strings_match_the_host_prefix_attributes_exactly() {
    // §4.4 逐字形态：HttpOnly + SameSite=Lax + Secure + Path=/ + Max-Age，无 Domain。
    let session = cookie_value(SESSION_COOKIE, "sid-1", 3_600);
    assert_eq!(
        session.to_str().unwrap(),
        "__Host-dz_session=sid-1; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=3600"
    );
    let state = cookie_value(STATE_COOKIE, "st-1", 600);
    assert_eq!(
        state.to_str().unwrap(),
        "__Host-dz_oidc_state=st-1; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=600"
    );
    let cleared = clear_cookie(STATE_COOKIE);
    assert_eq!(
        cleared.to_str().unwrap(),
        "__Host-dz_oidc_state=; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=0"
    );
}

#[test]
fn session_ids_and_nonces_are_high_entropy_and_fresh() {
    let first = random_b64url(SESSION_ID_BYTES);
    let second = random_b64url(SESSION_ID_BYTES);
    assert_eq!(first.len(), 43, "32 字节 → 43 个 base64url 字符（256-bit）");
    assert_ne!(first, second, "每次铸造必须新鲜");
    assert!(
        first
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "铸造值必须是 base64url 字符集（cookie 安全）"
    );
    let nonce = random_b64url(NONCE_BYTES);
    assert_eq!(nonce.len(), 43);
}

#[test]
fn config_validation_rejects_broken_origins_and_windows() {
    let mut config = test_config("https://idp.example");
    config.issuer = "idp.example".into();
    assert!(
        OidcRelyingParty::new(
            config.clone(),
            test_store(),
            test_policy(),
            test_sessions(),
            Arc::new(SystemClock)
        )
        .is_err(),
        "issuer 必须是绝对 URL"
    );
    let mut config = test_config("https://idp.example");
    config.callback_path = "api/v1/auth/callback".into();
    assert!(
        OidcRelyingParty::new(
            config.clone(),
            test_store(),
            test_policy(),
            test_sessions(),
            Arc::new(SystemClock)
        )
        .is_err(),
        "callback_path 必须以 / 开头"
    );
    let mut config = test_config("https://idp.example");
    config.session_idle_seconds = 9_000;
    config.session_absolute_seconds = 3_600;
    assert!(
        OidcRelyingParty::new(
            config.clone(),
            test_store(),
            test_policy(),
            test_sessions(),
            Arc::new(SystemClock)
        )
        .is_err(),
        "空闲窗不得越过绝对窗（ck_login_window 前提）"
    );
    let mut config = test_config("https://idp.example");
    config.scope = "profile email".into();
    assert!(
        OidcRelyingParty::new(
            config,
            test_store(),
            test_policy(),
            test_sessions(),
            Arc::new(SystemClock)
        )
        .is_err(),
        "scope 必须含 openid"
    );
    let good = test_config("https://idp.example");
    assert!(OidcRelyingParty::new(
        good,
        test_store(),
        test_policy(),
        test_sessions(),
        Arc::new(SystemClock)
    )
    .is_ok());
}

#[test]
fn percent_encode_keeps_unreserved_bytes_only() {
    assert_eq!(percent_encode("abcXYZ019-._~"), "abcXYZ019-._~");
    assert_eq!(percent_encode("a b"), "a%20b");
    assert_eq!(percent_encode("q=1&r=2"), "q%3D1%26r%3D2");
    assert_eq!(percent_encode("é"), "%C3%A9");
}

#[test]
fn the_client_secret_debug_output_is_redacted() {
    let rendered = format!(
        "{:?}",
        ClientSecret {
            value: "hunter2-secret".into(),
            auth_style: ClientAuthStyle::Basic
        }
    );
    assert_eq!(rendered, "ClientSecret(<redacted>)");
}

// —— 测试装配（无网络路径；假 IdP 的全流程钉子在 `super::oidc_flow_tests`） ——

fn test_config(issuer: &str) -> OidcConfig {
    OidcConfig {
        issuer: issuer.into(),
        client_id: "datazen-web".into(),
        client_secret: Some(ClientSecret {
            value: "hunter2-secret".into(),
            auth_style: ClientAuthStyle::Post,
        }),
        organization_id: "org-a".into(),
        public_origin: "https://rp.test".into(),
        callback_path: "/api/v1/auth/callback".into(),
        scope: "openid profile".into(),
        post_login_redirect: "/".into(),
        http_timeout: Duration::from_secs(5),
        discovery_ttl: Duration::from_secs(300),
        jwks_ttl: Duration::from_secs(300),
        clock_skew_leeway: Duration::from_secs(60),
        state_ttl: Duration::from_secs(600),
        pending_capacity: 8,
        session_idle_seconds: 1_800,
        session_absolute_seconds: 3_600,
    }
}

fn test_store() -> Arc<AdminStore> {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate");
    Arc::new(store)
}

fn test_policy() -> Arc<PolicyService> {
    Arc::new(
        PolicyService::new(
            test_store(),
            b"test-server-secret-32-bytes-minimum!!".to_vec(),
        )
        .expect("policy"),
    )
}

fn test_sessions() -> LoginSessions {
    LoginSessions::new(test_store())
}

fn test_rp(state_ttl_secs: u64, capacity: usize) -> OidcRelyingParty {
    let mut config = test_config("https://idp.example");
    config.state_ttl = Duration::from_secs(state_ttl_secs);
    config.pending_capacity = capacity;
    OidcRelyingParty::new(
        config,
        test_store(),
        test_policy(),
        test_sessions(),
        Arc::new(SystemClock),
    )
    .expect("rp")
}
