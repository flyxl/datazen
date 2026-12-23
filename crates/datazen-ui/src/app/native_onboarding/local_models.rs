use super::{Journey, Step};
use datazen_ui_api::{
    native_ai_profiles::{LocalModelAction, LocalModelDelivery, LocalModelReply},
    AiProviderType, ModelInfo,
};

/// No caller-supplied URL or provider metadata crosses this port.
pub enum CatalogRequest {
    Local(LocalModelAction),
    OfficialOpenAi { api_key: String, validate: bool },
}
pub type Dispatch = fn(CatalogRequest) -> Option<LocalModelDelivery>;

#[derive(Default)]
pub(super) struct Catalog {
    pub dispatch: Option<Dispatch>,
    pub pending: Option<bool>,
    pub models: Vec<ModelInfo>,
    pub reachable: bool,
    pub failed: bool,
    generation: u64,
}

fn is_official_base(endpoint: &str) -> bool {
    matches!(
        endpoint.trim(),
        "" | "https://api.openai.com/v1" | "https://api.openai.com/v1/"
    )
}

impl Journey {
    pub(super) fn show_unavailable_openai_catalog(&self) -> bool {
        self.state.step == Step::S2
            && self.ai_catalog.dispatch.is_some()
            && self.ai_draft.provider_type == AiProviderType::OpenAi
            && is_official_base(&self.ai_draft.endpoint.text)
            && self.ai_draft.api_key.text.is_empty()
    }

    pub(super) fn allows_catalog(&self, validate: bool) -> bool {
        let draft = &self.ai_draft;
        if self.state.step != Step::S2
            || self.ai_catalog.dispatch.is_none()
            || draft
                .extra
                .as_ref()
                .is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
        {
            return false;
        }
        let endpoint = draft.endpoint.text.trim();
        if draft.provider_type == AiProviderType::OpenAi {
            let key = &draft.api_key.text;
            return is_official_base(endpoint)
                && !key.is_empty()
                && key.len() <= 4096
                && key.bytes().all(|b| b.is_ascii_graphic());
        }
        // The shared Ollama preset writes this fixed placeholder. Neither it
        // nor any draft credential is copied into the local request.
        if !draft.is_ollama() || !matches!(draft.api_key.text.as_str(), "" | "ollama") {
            return false;
        }
        let loopback = endpoint == "http://127.0.0.1:11434/v1";
        if validate {
            let id = &draft.model.text;
            (loopback || endpoint.is_empty())
                && !id.is_empty()
                && id.len() <= 256
                && id.as_str() == id.trim()
                && !id.chars().any(char::is_control)
        } else {
            loopback
        }
    }

    pub(super) fn invalidate_catalog_result(&mut self) {
        let catalog = &mut self.ai_catalog;
        catalog.generation = catalog.generation.wrapping_add(1);
        catalog.pending = None;
        catalog.reachable = false;
        catalog.failed = false;
    }

    pub(super) fn retire_catalog(&mut self) {
        self.invalidate_catalog_result();
        self.ai_catalog.models.clear();
    }

    pub(super) fn start_catalog(&mut self, validate: bool) {
        if self.ai_catalog.pending.is_some() || !self.allows_catalog(validate) {
            return;
        }
        let (Some(dispatch), Some(child)) = (self.ai_catalog.dispatch, self.child.clone()) else {
            return;
        };
        let action = if self.ai_draft.provider_type == AiProviderType::OpenAi {
            CatalogRequest::OfficialOpenAi {
                api_key: self.ai_draft.api_key.text.clone(),
                validate,
            }
        } else if validate {
            CatalogRequest::Local(LocalModelAction::Validate(self.ai_draft.model.text.clone()))
        } else {
            CatalogRequest::Local(LocalModelAction::Fetch)
        };
        self.invalidate_catalog_result();
        if !validate {
            self.ai_catalog.models.clear();
        }
        let Some(rx) = dispatch(action) else {
            self.ai_catalog.failed = true;
            return;
        };
        let generation = self.ai_catalog.generation;
        self.ai_catalog.pending = Some(validate);
        if std::thread::Builder::new()
            .name("onboarding-local-catalog-reply".into())
            .spawn(move || {
                let reply = rx
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap_or(LocalModelReply::Unavailable);
                child.update(move |s, _| s.finish_catalog(generation, validate, reply));
            })
            .is_err()
        {
            self.invalidate_catalog_result();
            self.ai_catalog.failed = true;
        }
    }

    fn finish_catalog(&mut self, generation: u64, validate: bool, reply: LocalModelReply) {
        if self.ai_catalog.generation != generation || self.ai_catalog.pending != Some(validate) {
            return;
        }
        if !self.allows_catalog(validate) {
            self.retire_catalog();
            return;
        }
        self.ai_catalog.pending = None;
        match (validate, reply) {
            (false, LocalModelReply::Models(ids)) => {
                self.ai_catalog.models = ids
                    .into_iter()
                    .map(|id| ModelInfo {
                        display_name: id.clone(),
                        id,
                        context_window: 0,
                        supports_streaming: true,
                        supports_tools: false,
                    })
                    .collect()
            }
            (true, LocalModelReply::CatalogReachable) => self.ai_catalog.reachable = true,
            _ => self.ai_catalog.failed = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    fn unavailable(_: CatalogRequest) -> Option<LocalModelDelivery> {
        None
    }

    #[test]
    fn catalog_gates_official_and_local_routes_independently() {
        let mut s = Journey::default();
        s.state.step = Step::S2;
        s.ai_catalog.dispatch = Some(unavailable);
        assert!(s.show_unavailable_openai_catalog());
        assert!(!s.allows_catalog(false));
        s.ai_draft.endpoint = TextEdit::new("http://127.0.0.1:11434/v1");
        assert!(!s.show_unavailable_openai_catalog());
        assert!(!s.allows_catalog(false));
        s.ai_draft.api_key = TextEdit::new("fixture-only");
        assert!(!s.allows_catalog(false)); // official account + custom endpoint
        s.ai_draft.endpoint = TextEdit::new("https://api.openai.com/v1");
        assert!(s.allows_catalog(false));
        assert!(s.allows_catalog(true));
        s.ai_draft.endpoint = TextEdit::new("http://127.0.0.1:11434/v1");
        s.ai_draft.api_key = TextEdit::new(String::new());
        s.ai_draft
            .handle_provider_change(AiProviderType::Ollama, &[]);
        assert_eq!(s.ai_draft.api_key.text, "ollama");
        assert!(s.allows_catalog(false));
        s.ai_draft.model = TextEdit::new("fixture");
        assert!(s.allows_catalog(true));
        s.ai_draft.api_key = TextEdit::new("fixture-not-a-real-key");
        assert!(!s.allows_catalog(false));
        assert!(!s.allows_catalog(true));
        s.ai_draft.api_key = TextEdit::new(String::new());
        s.ai_draft.endpoint = TextEdit::new("http://127.0.0.1:11435/v1");
        assert!(!s.allows_catalog(false));
        assert!(!s.allows_catalog(true));
    }

    #[test]
    fn changing_step_or_draft_rejects_late_replies() {
        let mut s = Journey::default();
        s.state.step = Step::S2;
        s.ai_catalog.dispatch = Some(unavailable);
        s.ai_draft.provider_type = AiProviderType::Ollama;
        s.ai_draft.endpoint = TextEdit::new("http://127.0.0.1:11434/v1");
        s.ai_catalog.pending = Some(false);
        s.finish_catalog(0, false, LocalModelReply::Models(vec!["fixture".into()]));
        assert_eq!(s.ai_catalog.models[0].id, "fixture");
        s.ai_catalog.pending = Some(false);
        s.retire_catalog();
        s.finish_catalog(0, false, LocalModelReply::Models(vec!["stale".into()]));
        assert!(s.ai_catalog.models.is_empty());
        s.state.step = Step::S3;
        s.ai_catalog.pending = Some(false);
        s.finish_catalog(1, false, LocalModelReply::Models(vec!["late".into()]));
        assert!(s.ai_catalog.models.is_empty());
    }
}
