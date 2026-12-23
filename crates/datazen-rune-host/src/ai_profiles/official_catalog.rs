//! First-run OpenAI catalog. The caller gates provider/base and explicit button action.
//! No caller-supplied URL, proxy, model, prompt or request body crosses this boundary.
use datazen::ai::{
    http::{HttpClient, PublicInternet},
    protocol::{openai_chat::fetch_models_bounded, ProtocolConfig},
};
use datazen_ui_api::native_ai_profiles::{LocalModelDelivery, LocalModelReply as Reply};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

const OFFICIAL_BASE: &str = "https://api.openai.com/v1";
const TIMEOUT: Duration = Duration::from_secs(10);
static BUSY: AtomicBool = AtomicBool::new(false);

struct Lease;
impl Drop for Lease {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic())
}

fn map_ids(ids: impl IntoIterator<Item = String>, key: &str, validate: bool) -> Reply {
    let mut names = Vec::new();
    for id in ids {
        // Only typed model identifiers, never arbitrary server text or reflected credentials.
        if names.len() == 512
            || id.is_empty()
            || id.len() > 256
            || id.contains(key)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-/".contains(&b))
            || names.contains(&id)
        {
            return Reply::Unavailable;
        }
        names.push(id);
    }
    if validate {
        Reply::CatalogReachable
    } else {
        Reply::Models(names)
    }
}

pub(crate) fn begin_official_catalog(
    api_key: String,
    validate: bool,
) -> Option<LocalModelDelivery> {
    if !valid_key(&api_key) {
        return None;
    }
    BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .ok()?;
    let lease = Lease;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("onboarding-model-catalog".into())
        .spawn(move || {
            let _lease = lease;
            let reply = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| {
                    rt.block_on(async {
                        let cfg = ProtocolConfig {
                            http_client: HttpClient::with_policy(Arc::new(PublicInternet)),
                            api_base: OFFICIAL_BASE.to_owned(),
                            api_key,
                            max_tokens: 1,
                            max_request_timeout: TIMEOUT,
                        };
                        let items = tokio::time::timeout(TIMEOUT, fetch_models_bounded(&cfg))
                            .await
                            .ok()?
                            .ok()?;
                        Some(map_ids(
                            items.into_iter().map(|item| item.id),
                            &cfg.api_key,
                            validate,
                        ))
                    })
                })
                .unwrap_or(Reply::Unavailable);
            let _ = tx.send(reply);
        })
        .ok()?;
    Some(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    const FAKE: &str = "synthetic-test-only";
    #[test]
    fn malformed_key_cannot_start_a_worker() {
        for key in ["", " ", "x y", "x\ry", "x\ny", &"x".repeat(4097)] {
            assert!(begin_official_catalog(key.into(), false).is_none());
        }
    }
    #[test]
    fn catalog_actions_are_distinct() {
        let ids = ["gpt-4.1", "ft:gpt-4o:example"].map(String::from);
        assert!(matches!(map_ids(ids.clone(), FAKE, false),Reply::Models(names) if names == ids));
        assert!(matches!(map_ids(ids, FAKE, true), Reply::CatalogReachable));
    }
    #[test]
    fn malformed_or_reflected_data_is_not_displayed() {
        for id in ["", "bad id", "bad\nid", "prefix-synthetic-test-only"] {
            assert!(matches!(
                map_ids([id.into()], FAKE, false),
                Reply::Unavailable
            ));
        }
        assert!(matches!(
            map_ids((0..513).map(|i| format!("m-{i}")), FAKE, false),
            Reply::Unavailable
        ));
    }
}
