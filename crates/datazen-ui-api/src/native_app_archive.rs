//! Native application profile backup and restart-time restore port.

use std::path::PathBuf;

pub enum Request {
    Export { destination: PathBuf },
    RestoreOnRestart { source: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Exported,
    RestoreQueued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    InvalidArchive,
    KeyUnavailable,
    PathInsideProfile,
}
