//! Optional in-process read/accept contract for qualified SQLite Table Data.
//! No strings here are SQL. The host must independently verify the physical
//! source, configured preference, prior accepted page and each positive cell.
use std::num::NonZeroU64;

use crate::native_navigator_objects::Attachment;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferenceEpoch(NonZeroU64);

impl PreferenceEpoch {
    pub const fn new(value: NonZeroU64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub attachment: Attachment,
    pub preference_epoch: PreferenceEpoch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub context: Context,
    pub ui_tab: u32,
    pub read_generation: u32,
    pub catalog_database: String,
    pub catalog_schema: String,
    pub physical_database: String,
    pub physical_namespace: Option<String>,
    pub table: String,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub owner: Owner,
    pub prior_read_generation: u32,
    pub primary_key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporalDeclaration {
    DateTime,
    Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEvidence {
    pub row: u32,
    pub ordinal: u32,
    pub raw_name: String,
    pub declaration: TemporalDeclaration,
    pub raw_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(NonZeroU64);

impl Ticket {
    pub const fn new(value: NonZeroU64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub owner: Owner,
    pub ticket: Ticket,
    pub cells: Vec<CellEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ack {
    pub owner: Owner,
    pub ticket: Ticket,
}

/// Optional, application-wide setting for the qualified Native renderer only.
/// A passive read never reserves a review or claims a refused value is Off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsView {
    Writable { enabled: bool },
    Refused,
}

/// One-use, in-process protected-settings revision, not the data paint epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsRevision(NonZeroU64);

impl SettingsRevision {
    pub const fn new(value: NonZeroU64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> NonZeroU64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsReview {
    pub revision: SettingsRevision,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSave {
    Saved { enabled: bool },
    Unchanged { enabled: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsWriteError {
    Unsupported,
    Refused,
    Busy,
    Stale,
    Persistence,
}
