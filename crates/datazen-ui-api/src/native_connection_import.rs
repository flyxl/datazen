//! Native connection-share import. Only counts and an error classification
//! cross back to the UI. Paths and passphrases belong to the request.

use std::path::PathBuf;

pub enum Source {
    File(PathBuf),
    App { client: &'static str, path: PathBuf },
}

pub struct Request {
    pub epoch: u64,
    pub source: Source,
    pub password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    Read,
    Empty,
    PasswordRequired,
    WrongPassword,
    Format,
    Write,
}

pub struct Delivery {
    pub epoch: u64,
    pub result: Result<crate::ConnectionImportResult, Failure>,
}
