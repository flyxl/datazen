//! AI request builders, prompt types and stream event names.
pub mod mcp;
pub mod wire;

pub use mcp::*;
pub use wire::{
    AiRequest, PromptInfo, PromptOverrideEntry, PromptScenario, PromptSource, StreamChunkPayload,
    StreamErrorPayload, StreamUsage,
};

/// `onAiStreamChunk`'s channel (`requirePlatform().events.listenCrossWindow`).
pub const AI_STREAM_CHUNK_CHANNEL: &str = "ai:stream-chunk";
/// `onAiStreamError`'s channel.
pub const AI_STREAM_ERROR_CHANNEL: &str = "ai:stream-error";
/// `onAiConfigChanged`'s channel (the payload is the bare `isConfigured`
/// boolean).
pub const AI_CONFIG_CHANGED_CHANNEL: &str = "ai:config-changed";
