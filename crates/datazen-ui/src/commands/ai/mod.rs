pub mod mcp;
pub mod wire;

pub use mcp::*;
pub use wire::{
    AiRequest, PromptInfo, PromptOverrideEntry, PromptScenario, PromptSource, StreamChunkPayload,
    StreamErrorPayload, StreamUsage,
};

pub const AI_STREAM_CHUNK_CHANNEL: &str = "ai:stream-chunk";
pub const AI_STREAM_ERROR_CHANNEL: &str = "ai:stream-error";
pub const AI_CONFIG_CHANGED_CHANNEL: &str = "ai:config-changed";
