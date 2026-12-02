//! The private runtime handshake for the native assistant drawer.
use crate::{BuiltinLanguage, NativeQueryDatabase};

#[derive(Clone, Copy)]
pub enum NativeAiRole {
    User,
    Assistant,
}

pub struct NativeAiMessage {
    pub role: NativeAiRole,
    pub text: String,
}

pub struct NativeAiChatRequest {
    pub language: BuiltinLanguage,
    pub connection_id: Option<String>,
    /// An explicit worksheet selection, when its driver exposes multiple choices.
    pub target: Option<NativeQueryDatabase>,
    pub agent: bool,
    pub messages: Vec<NativeAiMessage>,
}

pub enum NativeAiChatUpdate {
    Text { id: String, delta: String },
    Finished { id: String, succeeded: bool },
}
