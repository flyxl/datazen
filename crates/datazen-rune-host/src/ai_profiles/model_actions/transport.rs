//! Strictly one credential-free local Ollama origin. Uses shared protocol and provider code.
//! The caller must not dispatch unless an explicit current dialog action owns the request.
use super::model_actions::{models, Action, Job, Outcome, Refusal, OLLAMA};
use datazen::ai::{
    http::{EgressPolicy, HttpClient},
    protocol::{openai_chat::fetch_models_bounded, ProtocolConfig},
};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::Duration,
};

struct LocalOnly;
impl EgressPolicy for LocalOnly {
    fn allows(&self, addr: IpAddr) -> bool {
        addr == IpAddr::V4(Ipv4Addr::LOCALHOST)
    }
}
impl Job {
    pub(crate) async fn execute(&self) -> Result<Outcome, Refusal> {
        // A policy client disables environment proxies, pins IP and refuses redirects.
        let http = HttpClient::with_policy(Arc::new(LocalOnly));
        tokio::time::timeout(Duration::from_secs(10), async {
            if self.ticket.action == Action::Validate
                && self.model.as_deref().unwrap_or("").trim().is_empty()
            {
                return Err(Refusal::InvalidModel);
            }
            let cfg = ProtocolConfig {
                http_client: http,
                api_base: OLLAMA.to_owned(),
                api_key: "ollama".into(),
                max_tokens: 1,
                max_request_timeout: Duration::from_secs(10),
            };
            let items = fetch_models_bounded(&cfg)
                .await
                .map_err(|_| Refusal::Unavailable)?;
            match self.ticket.action {
                Action::Fetch => models(items.into_iter().map(|item| item.id)),
                Action::Validate => Ok(Outcome::CatalogReachable),
            }
        })
        .await
        .map_err(|_| Refusal::Unavailable)?
    }
}
