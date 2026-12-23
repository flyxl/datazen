//! Owned, path-free operations for the stock legacy snippet collection.

use crate::Snippet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub ui_epoch: u64,
    pub operation_serial: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Refresh,
    Add {
        name: String,
        sql: String,
    },
    Edit {
        expected: Snippet,
        sql: String,
    },
    Delete {
        expected: Snippet,
    },
    AddSettings {
        prefix: String,
        sql: String,
        description: String,
    },
    EditSettings {
        expected: Snippet,
        prefix: String,
        sql: String,
        description: String,
    },
}

const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;

impl Request {
    /// Check the owned payload both before enqueue and in the worker. Host
    /// storage applies its independent exact-document bound at commit.
    pub fn validate(&self) -> Result<(), Error> {
        fn fields(name: &str, sql: &str, allow_blank_sql: bool) -> Result<(), Error> {
            if name.len().saturating_add(sql.len()) > MAX_DOCUMENT_BYTES {
                return Err(Error::TooLarge);
            }
            if name.trim().is_empty() || (!allow_blank_sql && sql.trim().is_empty()) {
                return Err(Error::Invalid);
            }
            Ok(())
        }
        fn settings(
            prefix: &str,
            sql: &str,
            description: &str,
            old: Option<&str>,
        ) -> Result<(), Error> {
            fields(prefix, sql, false)?;
            if prefix != prefix.trim() || (old != Some(prefix) && !valid_settings_prefix(prefix)) {
                return Err(Error::Invalid);
            }
            if prefix
                .len()
                .saturating_add(sql.len())
                .saturating_add(description.len())
                > MAX_DOCUMENT_BYTES
            {
                return Err(Error::TooLarge);
            }
            Ok(())
        }
        match self {
            Self::Refresh => Ok(()),
            Self::Add { name, sql } => fields(name, sql, false),
            Self::Edit { expected, sql } => {
                // A legacy row can contain blank SQL; the new SQL cannot.
                fields(&expected.name, &expected.sql, true)?;
                fields(&expected.name, sql, false)
            }
            Self::Delete { expected } => fields(&expected.name, &expected.sql, true),
            Self::AddSettings {
                prefix,
                sql,
                description,
            } => settings(prefix, sql, description, None),
            Self::EditSettings {
                expected,
                prefix,
                sql,
                description,
            } => {
                fields(&expected.name, &expected.sql, true)?;
                settings(prefix, sql, description, Some(&expected.name))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Busy,
    Stale,
    Invalid,
    TooLarge,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Refreshed(Vec<Snippet>),
    Applied(Vec<Snippet>),
    Unchanged(Vec<Snippet>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Delivery {
    pub owner: Owner,
    pub result: Result<Outcome, Error>,
}

pub fn valid_settings_prefix(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'*'))
}
