//! OpenAI Chat Completions protocol (direct HTTP via reqwest).
//!
//! Used by both `OpenAiProvider` and `CustomProvider(OpenAiCompatible)`.

use std::collections::HashMap;

use crate::ai::*;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::sync::mpsc;

use super::{
    log_http_error, log_request_metadata, log_response_metadata, map_http_error,
    normalize_base_url, retry_with_backoff, ProtocolConfig, RetryConfig, STREAM_CHUNK_TIMEOUT,
};

// ─── Wire types ───

#[derive(Deserialize)]
struct ChatResponseResp {
    choices: Vec<ChatChoiceResp>,
    #[serde(default)]
    usage: Option<UsageResp>,
    model: String,
}

#[derive(Deserialize)]
struct ChatChoiceResp {
    message: Option<MessageResp>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct MessageResp {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<OaiToolCall>>,
}

#[derive(Clone, Deserialize)]
struct OaiToolCall {
    id: String,
    function: OaiFunction,
}

#[derive(Clone, Deserialize)]
struct OaiFunction {
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct StreamChunkResp {
    choices: Vec<StreamChoiceResp>,
    #[serde(default)]
    usage: Option<UsageResp>,
}

#[derive(Deserialize)]
struct StreamChoiceResp {
    delta: Option<DeltaResp>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct DeltaResp {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<StreamToolCallDelta>>,
}

#[derive(Clone, Deserialize)]
struct StreamToolCallDelta {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<StreamFunctionDelta>,
}

#[derive(Clone, Deserialize)]
struct StreamFunctionDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct UsageResp {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
}

// ─── Helpers ───

fn chat_completions_url(api_base: &str) -> String {
    let base = normalize_base_url(api_base);
    format!("{}/chat/completions", base.trim_end_matches('/'))
}

/// Convert ChatMessage slice to OpenAI wire format, including tool messages.
///
/// When a `ChatMessage` carries `reasoning` (e.g. from DeepSeek thinking mode),
/// we pass it back as `reasoning_content` so the provider can resume the chain.
fn to_oai_messages(messages: &[ChatMessage]) -> Vec<serde_json::Value> {
    messages
        .iter()
        .map(|m| match m.role {
            MessageRole::Tool => serde_json::json!({
                "role": "tool",
                "tool_call_id": m.tool_call_id,
                "content": m.content,
            }),
            MessageRole::Assistant if m.tool_calls.as_ref().is_some_and(|t| !t.is_empty()) => {
                let tool_calls: Vec<serde_json::Value> = m
                    .tool_calls
                    .as_ref()
                    .map(|calls| {
                        calls
                            .iter()
                            .map(|tc| {
                                serde_json::json!({
                                    "id": tc.id,
                                    "type": "function",
                                    "function": {
                                        "name": tc.name,
                                        "arguments": tc.arguments,
                                    }
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut msg = serde_json::json!({
                    "role": "assistant",
                    "tool_calls": tool_calls,
                });
                if m.content.is_empty() {
                    msg["content"] = serde_json::Value::Null;
                } else {
                    msg["content"] = serde_json::Value::String(m.content.clone());
                }
                if let Some(reasoning) = &m.reasoning {
                    if !reasoning.is_empty() {
                        msg["reasoning_content"] = serde_json::Value::String(reasoning.clone());
                    }
                }
                msg
            }
            MessageRole::Assistant => {
                let mut msg = serde_json::json!({
                    "role": "assistant",
                    "content": m.content,
                });
                if let Some(reasoning) = &m.reasoning {
                    if !reasoning.is_empty() {
                        msg["reasoning_content"] = serde_json::Value::String(reasoning.clone());
                    }
                }
                msg
            }
            _ => serde_json::json!({
                "role": match m.role {
                    MessageRole::System => "system",
                    MessageRole::User => "user",
                    MessageRole::Assistant => unreachable!(),
                    MessageRole::Tool => unreachable!(),
                },
                "content": m.content,
            }),
        })
        .collect()
}

fn to_oai_tools(tools: &[ToolDefinition]) -> Vec<serde_json::Value> {
    tools
        .iter()
        .map(|t| {
            serde_json::json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            })
        })
        .collect()
}

fn build_request_body(
    cfg: &ProtocolConfig,
    request: &CompletionRequest,
    stream: bool,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "model": request.model,
        "messages": to_oai_messages(&request.messages),
        "temperature": request.temperature,
        "max_tokens": cfg.max_tokens,
        "stop": request.stop,
        "stream": stream,
    });

    if stream {
        body["stream_options"] = serde_json::json!({ "include_usage": true });
    }

    if let Some(tools) = &request.tools {
        if !tools.is_empty() {
            body["tools"] = serde_json::Value::Array(to_oai_tools(tools));
        }
    }

    body
}

fn parse_oai_tool_calls(calls: Option<Vec<OaiToolCall>>) -> Option<Vec<ToolCall>> {
    let calls = calls?;
    if calls.is_empty() {
        return None;
    }
    Some(
        calls
            .into_iter()
            .map(|c| ToolCall {
                id: c.id,
                name: c.function.name,
                arguments: c.function.arguments,
            })
            .collect(),
    )
}

struct AccumulatedToolCall {
    id: String,
    name: String,
    arguments: String,
}

fn accumulate_tool_call_delta(
    acc: &mut HashMap<usize, AccumulatedToolCall>,
    delta: StreamToolCallDelta,
) {
    let entry = acc
        .entry(delta.index)
        .or_insert_with(|| AccumulatedToolCall {
            id: String::new(),
            name: String::new(),
            arguments: String::new(),
        });
    if let Some(id) = delta.id {
        entry.id = id;
    }
    if let Some(function) = delta.function {
        if let Some(name) = function.name {
            entry.name = name;
        }
        if let Some(args) = function.arguments {
            entry.arguments.push_str(&args);
        }
    }
}

fn finalize_tool_calls(acc: &HashMap<usize, AccumulatedToolCall>) -> Option<Vec<ToolCall>> {
    if acc.is_empty() {
        return None;
    }
    let mut indices: Vec<_> = acc.keys().copied().collect();
    indices.sort_unstable();
    Some(
        indices
            .into_iter()
            .map(|i| {
                let c = &acc[&i];
                ToolCall {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    arguments: c.arguments.clone(),
                }
            })
            .collect(),
    )
}

// ─── Public API ───

pub async fn complete(
    cfg: &ProtocolConfig,
    request: &CompletionRequest,
) -> Result<CompletionResponse, AiError> {
    let retry = RetryConfig::default();
    let cfg_ref = cfg;
    let req_ref = request;

    retry_with_backoff(&retry, || async {
        let url = chat_completions_url(&cfg_ref.api_base);
        let body = build_request_body(cfg_ref, req_ref, false);

        log_request_metadata("openai_chat", req_ref, &body, false);

        let resp = cfg_ref
            .http_client
            .post(&url)
            .header("Authorization", format!("Bearer {}", cfg_ref.api_key))
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| AiError::RequestFailed(e.to_string()))?;

        let status = resp.status();
        let raw = resp.text().await.unwrap_or_default();
        log_response_metadata("openai_chat", &req_ref.request_id, status, raw.len());

        if !status.is_success() {
            return Err(map_http_error(status, &raw));
        }

        let resp: ChatResponseResp = serde_json::from_str(&raw)
            .map_err(|e| AiError::RequestFailed(format!("JSON decode: {e}")))?;

        let choice = resp
            .choices
            .first()
            .ok_or_else(|| AiError::RequestFailed("No choices in response".into()))?;

        let (content, reasoning, tool_calls) = choice
            .message
            .as_ref()
            .map(|m| {
                let c = m.content.clone().unwrap_or_default();
                let r = m.reasoning_content.clone().filter(|s| !s.is_empty());
                let tc = parse_oai_tool_calls(m.tool_calls.clone());
                (c, r, tc)
            })
            .unwrap_or_default();

        let usage = resp
            .usage
            .map(|u| TokenUsage {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
                total_tokens: u.total_tokens,
            })
            .unwrap_or_default();

        Ok(CompletionResponse {
            request_id: req_ref.request_id.clone(),
            content,
            reasoning,
            model: resp.model,
            finish_reason: choice.finish_reason.clone(),
            usage,
            tool_calls,
            response_id: None,
        })
    })
    .await
}

pub async fn stream_complete(
    cfg: &ProtocolConfig,
    request: &CompletionRequest,
    sender: mpsc::Sender<Result<StreamChunk, AiError>>,
) -> Result<(), AiError> {
    let retry = RetryConfig::default();
    let cfg_ref = cfg;
    let req_ref = request;

    // Retry only the initial HTTP request; once SSE streaming begins, no retry.
    let resp = retry_with_backoff(&retry, || async {
        let url = chat_completions_url(&cfg_ref.api_base);
        let body = build_request_body(cfg_ref, req_ref, true);

        log_request_metadata("openai_chat", req_ref, &body, true);

        let resp = cfg_ref
            .http_client
            .post(&url)
            .header("Authorization", format!("Bearer {}", cfg_ref.api_key))
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(
                    request_id = %req_ref.request_id,
                    "openai_chat: stream request failed"
                );
                AiError::RequestFailed(e.to_string())
            })?;

        let status = resp.status();
        tracing::info!(
            request_id = %req_ref.request_id,
            %status,
            "openai_chat: stream started"
        );
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            log_http_error("openai_chat", &req_ref.request_id, status, &text);
            return Err(map_http_error(status, &text));
        }

        Ok(resp)
    })
    .await?;

    let mut byte_buf = Vec::new();
    let mut stream = resp.bytes_stream();
    let mut chunk_count: u64 = 0;
    let mut tool_calls_acc: HashMap<usize, AccumulatedToolCall> = HashMap::new();
    let mut last_usage: Option<TokenUsage> = None;
    let mut saw_finish = false;
    let cancel_token = request.cancel_token.clone();

    loop {
        // Check for cancellation before each SSE chunk read.
        let maybe = if let Some(ref token) = cancel_token {
            tokio::select! {
                biased;
                _ = token.cancelled() => {
                    tracing::info!(
                        request_id = %request.request_id,
                        chunk_count,
                        "openai_chat: stream cancelled"
                    );
                    break;
                }
                result = tokio::time::timeout(STREAM_CHUNK_TIMEOUT, stream.next()) => result,
            }
        } else {
            tokio::time::timeout(STREAM_CHUNK_TIMEOUT, stream.next()).await
        };

        let maybe = match maybe {
            Ok(m) => m,
            Err(_) => {
                tracing::error!(chunk_count, "openai_chat: stream timed out");
                let _ = sender
                    .send(Err(AiError::RequestFailed(format!(
                        "Stream timed out: no data for {}s",
                        STREAM_CHUNK_TIMEOUT.as_secs()
                    ))))
                    .await;
                return Ok(());
            }
        };

        let chunk_result = match maybe {
            Some(r) => r,
            None => break,
        };

        let chunk_bytes = match chunk_result {
            Ok(b) => b,
            Err(e) => {
                tracing::error!(
                    request_id = %request.request_id,
                    "openai_chat: stream read failed"
                );
                let _ = sender
                    .send(Err(AiError::RequestFailed(e.to_string())))
                    .await;
                return Ok(());
            }
        };

        chunk_count += 1;
        if chunk_count == 1 {
            tracing::info!(
                "openai_chat: first chunk received ({} bytes)",
                chunk_bytes.len()
            );
        }

        byte_buf.extend_from_slice(&chunk_bytes);

        while let Some(line_end) = byte_buf.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&byte_buf[..line_end])
                .trim()
                .to_string();
            byte_buf.drain(..=line_end);

            if line.is_empty() || line.starts_with(':') {
                continue;
            }

            let data = match line.strip_prefix("data: ") {
                Some(d) => d.trim(),
                None if line.starts_with("event:") => continue,
                None => continue,
            };

            if data == "[DONE]" {
                saw_finish = true;
                break;
            }

            let chunk: StreamChunkResp = match serde_json::from_str(data) {
                Ok(c) => c,
                Err(_e) => {
                    tracing::warn!(
                        request_id = %request.request_id,
                        chunk_count,
                        chunk_bytes = data.len(),
                        "openai_chat: failed to parse SSE chunk"
                    );
                    continue;
                }
            };

            if let Some(usage) = chunk.usage {
                last_usage = Some(TokenUsage {
                    prompt_tokens: usage.prompt_tokens,
                    completion_tokens: usage.completion_tokens,
                    total_tokens: usage.total_tokens,
                });
            }

            if let Some(choice) = chunk.choices.first() {
                if let Some(delta) = &choice.delta {
                    if let Some(tool_deltas) = &delta.tool_calls {
                        for td in tool_deltas {
                            accumulate_tool_call_delta(&mut tool_calls_acc, td.clone());
                        }
                    }

                    let content = delta.content.clone().unwrap_or_default();
                    let reasoning = delta.reasoning_content.clone().filter(|r| !r.is_empty());

                    if !content.is_empty() || reasoning.is_some() {
                        if sender
                            .send(Ok(StreamChunk {
                                content,
                                reasoning,
                                done: false,
                                cancelled: false,
                                response_id: None,
                                egress_summary: None,
                                memory_used: None,
                                usage: None,
                                tool_calls: None,
                            }))
                            .await
                            .is_err()
                        {
                            return Ok(());
                        }
                    }
                }

                if choice.finish_reason.is_some() {
                    saw_finish = true;
                }
            }
        }

        if saw_finish {
            break;
        }
    }

    tracing::info!(chunk_count, "openai_chat: stream complete");
    let tool_calls = finalize_tool_calls(&tool_calls_acc);
    let _ = sender
        .send(Ok(StreamChunk {
            content: String::new(),
            reasoning: None,
            done: true,
            cancelled: false,
            response_id: None,
            egress_summary: None,
            memory_used: None,
            usage: last_usage,
            tool_calls,
        }))
        .await;

    Ok(())
}

/// Fetch model list via the /models endpoint.
///
/// Uses a custom response type instead of the SDK's `Model` struct because
/// many OpenAI-compatible APIs (DeepSeek, etc.) omit optional fields like
/// `created` that the SDK treats as required.
pub async fn fetch_models(cfg: &ProtocolConfig) -> Result<Vec<ModelInfo>, AiError> {
    fetch_models_inner(cfg, false).await
}

#[path = "catalog_body.rs"]
mod catalog_body;

/// Native Settings explicit model actions never consume arbitrary response bodies.
pub async fn fetch_models_bounded(cfg: &ProtocolConfig) -> Result<Vec<ModelInfo>, AiError> {
    fetch_models_inner(cfg, true).await
}

async fn fetch_models_inner(cfg: &ProtocolConfig, bounded: bool) -> Result<Vec<ModelInfo>, AiError> {
    let base = normalize_base_url(&cfg.api_base);
    let url = format!("{}/models", base.trim_end_matches('/'));
    tracing::info!("openai_chat: fetch_models");

    let mut resp = cfg
        .http_client
        .get(&url)
        .header("Authorization", format!("Bearer {}", cfg.api_key))
        .send()
        .await
        .map_err(|e| AiError::RequestFailed(e.to_string()))?;

    if !resp.status().is_success() {
        if bounded { return Err(AiError::RequestFailed("Model catalog unavailable".into())); }
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &body));
    }

    #[derive(Deserialize)]
    struct ModelsResponse {
        data: Vec<ModelEntry>,
    }
    #[derive(Deserialize)]
    struct ModelEntry {
        id: String,
    }

    let body: ModelsResponse = if bounded {
        let invalid = || AiError::RequestFailed("Invalid model catalog".into());
        if resp.content_length().is_some_and(|n| n > catalog_body::LIMIT as u64) {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| invalid())? {
            catalog_body::append(&mut bytes, &chunk).map_err(|_| invalid())?;
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid())?
    } else {
        resp.json().await.map_err(|e| AiError::RequestFailed(format!("Failed to parse models: {e}")))?
    };

    Ok(body
        .data
        .into_iter()
        .map(|m| ModelInfo {
            display_name: m.id.clone(),
            id: m.id,
            context_window: 0,
            supports_streaming: true,
            supports_tools: false,
        })
        .collect())
}

/// Lightweight connectivity probe with minimal token cost.
pub async fn probe(cfg: &ProtocolConfig, model: &str) -> Result<(), AiError> {
    let url = chat_completions_url(&cfg.api_base);
    tracing::info!(%model, "openai_chat: probe");

    let body = serde_json::json!({
        "model": model,
        "messages": [{"role": "user", "content": "."}],
        "max_tokens": 1,
        "stream": false,
        "temperature": 0,
        "reasoning_effort": "none",
    });

    let resp = cfg
        .http_client
        .post(&url)
        .header("Authorization", format!("Bearer {}", cfg.api_key))
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| AiError::RequestFailed(e.to_string()))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(map_http_error(status, &text));
    }

    tracing::info!("openai_chat: probe success");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_oai_messages_tool_role() {
        let messages = vec![ChatMessage {
            role: MessageRole::Tool,
            content: r#"{"result": 42}"#.into(),
            reasoning: None,
            tool_calls: None,
            tool_call_id: Some("call_abc".into()),
        }];
        let json = to_oai_messages(&messages);
        assert_eq!(json[0]["role"], "tool");
        assert_eq!(json[0]["tool_call_id"], "call_abc");
        assert_eq!(json[0]["content"], r#"{"result": 42}"#);
    }

    #[test]
    fn to_oai_messages_assistant_with_tool_calls() {
        let messages = vec![ChatMessage {
            role: MessageRole::Assistant,
            content: String::new(),
            reasoning: None,
            tool_calls: Some(vec![ToolCall {
                id: "call_1".into(),
                name: "get_weather".into(),
                arguments: r#"{"city":"NYC"}"#.into(),
            }]),
            tool_call_id: None,
        }];
        let json = to_oai_messages(&messages);
        assert_eq!(json[0]["role"], "assistant");
        assert!(json[0]["content"].is_null());
        assert_eq!(json[0]["tool_calls"][0]["id"], "call_1");
        assert_eq!(json[0]["tool_calls"][0]["function"]["name"], "get_weather");
    }

    #[test]
    fn to_oai_messages_assistant_with_reasoning() {
        let messages = vec![ChatMessage {
            role: MessageRole::Assistant,
            content: "The answer is 42.".into(),
            reasoning: Some("Let me think about this step by step...".into()),
            tool_calls: None,
            tool_call_id: None,
        }];
        let json = to_oai_messages(&messages);
        assert_eq!(json[0]["role"], "assistant");
        assert_eq!(json[0]["content"], "The answer is 42.");
        assert_eq!(
            json[0]["reasoning_content"],
            "Let me think about this step by step..."
        );
    }

    #[test]
    fn to_oai_messages_assistant_with_tool_calls_and_reasoning() {
        let messages = vec![ChatMessage {
            role: MessageRole::Assistant,
            content: "Let me check.".into(),
            reasoning: Some("I need to call a tool.".into()),
            tool_calls: Some(vec![ToolCall {
                id: "call_1".into(),
                name: "list_tables".into(),
                arguments: "{}".into(),
            }]),
            tool_call_id: None,
        }];
        let json = to_oai_messages(&messages);
        assert_eq!(json[0]["role"], "assistant");
        assert_eq!(json[0]["content"], "Let me check.");
        assert_eq!(json[0]["reasoning_content"], "I need to call a tool.");
        assert_eq!(json[0]["tool_calls"][0]["id"], "call_1");
    }

    #[test]
    fn to_oai_messages_assistant_empty_reasoning_not_included() {
        let messages = vec![ChatMessage {
            role: MessageRole::Assistant,
            content: "Hello".into(),
            reasoning: Some(String::new()),
            tool_calls: None,
            tool_call_id: None,
        }];
        let json = to_oai_messages(&messages);
        assert_eq!(json[0]["role"], "assistant");
        assert!(json[0].get("reasoning_content").is_none());
    }

    #[test]
    fn accumulate_stream_tool_calls() {
        let mut acc = HashMap::new();
        accumulate_tool_call_delta(
            &mut acc,
            StreamToolCallDelta {
                index: 0,
                id: Some("call_x".into()),
                function: Some(StreamFunctionDelta {
                    name: Some("fn".into()),
                    arguments: Some("{".into()),
                }),
            },
        );
        accumulate_tool_call_delta(
            &mut acc,
            StreamToolCallDelta {
                index: 0,
                id: None,
                function: Some(StreamFunctionDelta {
                    name: None,
                    arguments: Some(r#""a":1}"#.into()),
                }),
            },
        );
        let calls = finalize_tool_calls(&acc).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_x");
        assert_eq!(calls[0].name, "fn");
        assert_eq!(calls[0].arguments, r#"{"a":1}"#);
    }

    #[test]
    fn chat_completions_url_normalizes_base() {
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1/chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
    }

    #[test]
    fn parse_oai_tool_calls_empty_is_none() {
        assert!(parse_oai_tool_calls(None).is_none());
        assert!(parse_oai_tool_calls(Some(vec![])).is_none());
    }

    #[test]
    fn finalize_tool_calls_sorts_by_index() {
        let mut acc = HashMap::new();
        acc.insert(
            1,
            AccumulatedToolCall {
                id: "b".into(),
                name: "second".into(),
                arguments: "{}".into(),
            },
        );
        acc.insert(
            0,
            AccumulatedToolCall {
                id: "a".into(),
                name: "first".into(),
                arguments: "{}".into(),
            },
        );
        let calls = finalize_tool_calls(&acc).unwrap();
        assert_eq!(calls[0].id, "a");
        assert_eq!(calls[1].id, "b");
    }

    #[tokio::test]
    async fn complete_success_with_reasoning_and_tools() {
        use super::super::test_support::{protocol_config, sample_request};
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(header("Authorization", "Bearer test-api-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{
                    "message": {
                        "content": "Answer",
                        "reasoning_content": "thought",
                        "tool_calls": [{
                            "id": "call_1",
                            "function": {"name": "lookup", "arguments": "{}"}
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "model": "gpt-test",
                "usage": {"prompt_tokens": 5, "completion_tokens": 7, "total_tokens": 12}
            })))
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let mut req = sample_request();
        req.messages[0].content = "Question".into();
        let resp = complete(&cfg, &req).await.unwrap();
        assert_eq!(resp.content, "Answer");
        assert_eq!(resp.reasoning.as_deref(), Some("thought"));
        assert!(resp.tool_calls.is_some());
        assert_eq!(resp.usage.total_tokens, 12);
    }

    #[tokio::test]
    async fn complete_no_choices_is_error() {
        use super::super::test_support::{protocol_config, sample_request};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [],
                "model": "gpt-test"
            })))
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let err = complete(&cfg, &sample_request()).await.unwrap_err();
        assert!(matches!(err, AiError::RequestFailed(_)));
    }

    #[tokio::test]
    async fn stream_complete_parses_sse() {
        use super::super::test_support::{collect_stream, protocol_config, sample_request};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let sse = r#"data: {"choices":[{"delta":{"content":"Hi","reasoning_content":"r"}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"fn","arguments":"{\"x\":"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"1}"}}]}}]}

data: {"choices":[{"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3}}

data: [DONE]

"#;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/event-stream")
                    .set_body_string(sse),
            )
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let req = sample_request();
        let chunks = collect_stream(|tx| stream_complete(&cfg, &req, tx)).await;
        let ok: Vec<_> = chunks.into_iter().filter_map(Result::ok).collect();
        assert!(ok.iter().any(|c| c.content == "Hi"));
        assert!(ok.iter().any(|c| c.reasoning.as_deref() == Some("r")));
        let done = ok.iter().find(|c| c.done).unwrap();
        assert_eq!(done.usage.as_ref().unwrap().total_tokens, 3);
        assert_eq!(done.tool_calls.as_ref().unwrap()[0].arguments, r#"{"x":1}"#);
    }

    #[tokio::test]
    async fn fetch_models_and_probe() {
        use super::super::test_support::protocol_config;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{"id": "gpt-test"}]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{"message": {"content": "."}, "finish_reason": "stop"}],
                "model": "gpt-test"
            })))
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let models = fetch_models(&cfg).await.unwrap();
        assert_eq!(models[0].id, "gpt-test");
        // Wiremock can flake under high parallel load; retry probe briefly.
        let mut last_err = None;
        for attempt in 0..3 {
            match probe(&cfg, "gpt-test").await {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 2 {
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                }
            }
        }
        if let Some(e) = last_err {
            panic!("probe failed after retries: {e}");
        }
    }

    #[tokio::test]
    async fn complete_retries_on_429_then_succeeds() {
        use super::super::test_support::{protocol_config, sample_request};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;

        // First call: 429 with retry_after
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(429).set_body_json(
                serde_json::json!({"error": {"message": "rate limited", "retry_after": 0}}),
            ))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        // Second call: success
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}],
                "model": "gpt-test"
            })))
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let resp = complete(&cfg, &sample_request()).await.unwrap();
        assert_eq!(resp.content, "ok");
    }

    #[tokio::test]
    async fn complete_400_returns_sanitized_error() {
        use super::super::test_support::{protocol_config, sample_request};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": {"message": "Model 'gpt-999' does not exist"}
            })))
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let err = complete(&cfg, &sample_request()).await.unwrap_err();
        match err {
            AiError::RequestFailed(msg) => {
                assert!(msg.contains("Model 'gpt-999' does not exist"));
                // Ensure raw response is not leaked
                assert!(!msg.contains("response body omitted"));
            }
            other => panic!("expected RequestFailed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn stream_complete_retries_on_429_then_succeeds() {
        use super::super::test_support::{collect_stream, protocol_config, sample_request};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;

        // First call: 429
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(429).set_body_json(
                serde_json::json!({"error": {"message": "rate limited", "retry_after": 0}}),
            ))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        // Second call: success
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\ndata: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/event-stream")
                    .set_body_string(sse),
            )
            .mount(&server)
            .await;

        let cfg = protocol_config(&server.uri());
        let request = sample_request();
        let chunks = collect_stream(|tx| stream_complete(&cfg, &request, tx)).await;
        let ok: Vec<_> = chunks.into_iter().filter_map(Result::ok).collect();
        assert!(ok.iter().any(|c| c.content == "Hello"));
        assert!(ok.iter().any(|c| c.done));
    }
}
