//! Native save-picker export boundary. Credentials and the chosen path stay
//! inside the request and never appear in the delivery or diagnostics.

use std::path::PathBuf;

pub struct Request {
    pub epoch: u64,
    pub destination: PathBuf,
    pub password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    InvalidPassword,
    ReadProfiles,
    Encrypt,
    Write,
}

pub struct Delivery {
    pub epoch: u64,
    pub result: Result<u64, Failure>,
}
