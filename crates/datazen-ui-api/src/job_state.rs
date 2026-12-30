wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum JobState {
        Queued => "queued",
        Running => "running",
        Succeeded => "succeeded",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

impl JobState {
    pub fn from_str(value: &str) -> Option<Self> {
        [
            Self::Queued,
            Self::Running,
            Self::Succeeded,
            Self::Failed,
            Self::Cancelled,
        ]
        .into_iter()
        .find(|state| state.as_str() == value)
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[cfg(test)]
mod tests {
    use super::JobState;

    #[test]
    fn job_state_literals_are_pinned() {
        assert_eq!(JobState::Queued.as_str(), "queued");
        assert_eq!(JobState::Cancelled.as_str(), "cancelled");
        assert!(JobState::Queued.is_active());
        assert!(!JobState::Failed.is_active());
    }
}
