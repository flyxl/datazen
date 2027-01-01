use super::*;

fn headers(handle: Option<&str>, epoch: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(handle) = handle {
        headers.insert(SESSION_HANDLE_HEADER, handle.parse().expect("handle"));
    }
    if let Some(epoch) = epoch {
        headers.insert(RUNTIME_EPOCH_HEADER, epoch.parse().expect("epoch"));
    }
    headers
}

/// §3.2 的「仅提取」：合法头原样登记，缺头合法。
#[test]
fn wellformed_headers_are_extracted_and_absence_is_legal() {
    let params = extract_params(&headers(Some("dbs-1"), Some("7")));
    assert_eq!(params.handle.as_deref(), Some("dbs-1"));
    assert_eq!(params.runtime_epoch, Some(7));
    assert!(params.malformed.is_empty());

    let params = extract_params(&HeaderMap::new());
    assert_eq!(params, SessionParams::default(), "无头也合法");
}

/// 形状非法的 epoch 不被本层拒绝，登记后交消费方（§3.2）。
#[test]
fn a_malformed_epoch_is_registered_not_rejected() {
    let params = extract_params(&headers(Some("dbs-1"), Some("not-a-number")));
    assert_eq!(params.runtime_epoch, None);
    assert_eq!(params.malformed, vec![RUNTIME_EPOCH_HEADER]);
    assert_eq!(
        params.handle.as_deref(),
        Some("dbs-1"),
        "坏 epoch 不影响句柄"
    );
}
