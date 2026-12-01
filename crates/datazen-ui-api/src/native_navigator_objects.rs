//! Typed, connection-scoped worker port for the mounted Navigator's triggers.

use std::sync::mpsc::Receiver;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub connection: String,
    pub generation: u32,
    pub attachment_token: String,
    pub engine: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub name: String,
    pub schema: Option<String>,
    pub target_schema: Option<String>,
    pub target_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerTarget {
    pub database: String,
    pub trigger: Trigger,
}

pub enum Operation {
    List { database: String },
    Definition(TriggerTarget),
}

pub struct Request {
    pub attachment: Attachment,
    pub operation: Operation,
}

pub enum Reply {
    Objects(Vec<Trigger>),
    Definition(String),
}

pub type Pending = Receiver<Result<Reply, String>>;
