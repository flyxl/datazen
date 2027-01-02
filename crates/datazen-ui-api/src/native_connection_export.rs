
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
