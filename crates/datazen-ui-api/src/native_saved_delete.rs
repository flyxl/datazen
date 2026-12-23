//! Desktop-only saved-profile deletion confirmation protocol.
use std::sync::atomic::{AtomicU64, Ordering};

static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    window: u64,
    generation: u64,
}

impl Owner {
    pub fn next(window: u64) -> Option<Self> {
        let previous = GENERATION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        Some(Self {
            window,
            generation: previous + 1,
        })
    }

    pub fn generation(self) -> u64 {
        self.generation
    }
}

use crate::native_sql_close::{Outcome as CloseOutcome, Owner as LiveOwner};

pub enum Request {
    Prepare {
        owner: Owner,
        id: String,
        expected_name: String,
    },
    Confirm {
        owner: Owner,
        id: String,
    },
    PrepareConnected {
        owner: Owner,
        id: String,
        expected_name: String,
        live: LiveOwner,
    },
    ConfirmConnected {
        owner: Owner,
        id: String,
        live: LiveOwner,
    },
}

pub enum Outcome {
    Prompt {
        id: String,
        name: String,
    },
    Removed {
        id: String,
    },
    ConnectedFinished {
        live: LiveOwner,
        close: CloseOutcome,
        removal: Result<(), String>,
    },
    Stale,
    Active,
    Unavailable,
    Failed(String),
}

pub struct Delivery {
    pub owner: Owner,
    pub outcome: Outcome,
}

impl Request {
    pub fn owner(&self) -> Owner {
        match self {
            Self::Prepare { owner, .. }
            | Self::Confirm { owner, .. }
            | Self::PrepareConnected { owner, .. }
            | Self::ConfirmConnected { owner, .. } => *owner,
        }
    }
}
