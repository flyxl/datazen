use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
};

use datazen::ai::{AiProviderRegistry, ChatMessage, CompletionRequest, MessageRole};
use datazen_ui_api::{
    native_data_sync_explain::{Error, Summary},
    AdapterDelivery, BuiltinLanguage,
};
use tokio_util::sync::CancellationToken;

use crate::ai_profiles::NativeAiProfileStore;

pub(super) struct Worker {
    data_dir: PathBuf,
    cancellation: CancellationToken,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub(super) fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            cancellation: CancellationToken::new(),
            thread: None,
        }
    }

    pub(super) fn begin(
        &mut self,
        epoch: u64,
        summary: Summary,
        reply: mpsc::Sender<AdapterDelivery>,
        alive: Arc<AtomicBool>,
    ) -> bool {
        if !self.cancellation.is_cancelled()
            && self
                .thread
                .as_ref()
                .is_some_and(|worker| !worker.is_finished())
        {
            return false;
        }
        self.cancellation = CancellationToken::new();
        let cancellation = self.cancellation.clone();
        let data_dir = self.data_dir.clone();
        self.thread = thread::Builder::new()
            .name("datazen-sync-explain".into())
            .spawn(move || {
                let result = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => {
                        runtime.block_on(explain(&data_dir, summary, cancellation.clone()))
                    }
                    Err(_) => Err(Error::Failed),
                };
                if alive.load(Ordering::Acquire) && !cancellation.is_cancelled() {
                    let _ = reply.send(AdapterDelivery::NativeDataSyncExplained { epoch, result });
                }
            })
            .ok();
        self.thread.is_some()
    }

    pub(super) fn cancel(&self) {
        self.cancellation.cancel();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

async fn explain(
    data_dir: &Path,
    summary: Summary,
    cancellation: CancellationToken,
) -> Result<String, Error> {
    if cancellation.is_cancelled() {
        return Err(Error::Failed);
    }
    let config = NativeAiProfileStore::new(data_dir)
        .active_provider()
        .map_err(|_| Error::Failed)?
        .ok_or(Error::NotConfigured)?;
    let providers = AiProviderRegistry::with_http_client(datazen::ai::http::HttpClient::desktop());
    providers.ensure_registered().await;
    let provider = providers
        .get(&config.provider_type)
        .await
        .ok_or(Error::Failed)?;
    tokio::select! {
        () = cancellation.cancelled() => Err(Error::Failed),
        result = async {
            provider.initialize(&config).await.map_err(|_| Error::Failed)?;
            let request = request(config.model, summary, cancellation.clone());
            let response = provider.complete(&request).await.map_err(|_| Error::Failed)?;
            if response.content.trim().is_empty() {
                return Err(Error::Failed);
            }
            Ok(response.content)
        } => result,
    }
}

fn request(model: String, summary: Summary, cancel_token: CancellationToken) -> CompletionRequest {
    let language = match summary.language {
        BuiltinLanguage::English => "English",
        BuiltinLanguage::SimplifiedChinese => "Simplified Chinese",
    };
    let content = format!(
        "Explain these aggregate Data Sync comparison results in {language}. \
         Explain the effect of the proposed insertions, updates and deletions. \
         Do not infer table contents, database structure, or that changes have been applied.\n\n\
         Inserts: {}\nUpdates: {}\nDeletes: {}\nUnchanged tables: {}",
        summary.inserts, summary.updates, summary.deletes, summary.unchanged_tables,
    );
    CompletionRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        model,
        messages: vec![ChatMessage {
            role: MessageRole::User,
            content,
            reasoning: None,
            tool_calls: None,
            tool_call_id: None,
        }],
        temperature: Some(0.3),
        stop: None,
        tools: None,
        previous_response_id: None,
        cancel_token: Some(cancel_token),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn requires_an_active_provider_and_does_not_start_when_cancelled() {
        let home = tempfile::tempdir().expect("test directory");
        let cancelled = CancellationToken::new();
        assert_eq!(
            explain(home.path(), Summary::default(), cancelled.clone()).await,
            Err(Error::NotConfigured)
        );
        cancelled.cancel();
        assert_eq!(
            explain(home.path(), Summary::default(), cancelled).await,
            Err(Error::Failed)
        );
    }

    #[test]
    fn model_request_only_contains_the_aggregate_report() {
        let report = Summary {
            inserts: 2,
            updates: 3,
            deletes: 5,
            unchanged_tables: 7,
            language: BuiltinLanguage::SimplifiedChinese,
        };
        let request = request("fixture-model".into(), report, CancellationToken::new());
        assert!(request.tools.is_none() && request.previous_response_id.is_none());
        assert_eq!(request.messages.len(), 1);
        assert!(request.messages[0].content.contains("Simplified Chinese"));
        assert!(request.messages[0]
            .content
            .ends_with("Inserts: 2\nUpdates: 3\nDeletes: 5\nUnchanged tables: 7"));
    }
}
