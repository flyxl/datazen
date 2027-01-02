#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Workflow,
    Dashboard,
    MigrationPreset,
    MigrationCheckpoint,
    Favorite,
    NamedView,
    McpPermission,
    OAuthGrant,
    AiContext,
    History,
    UiPreference,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Inspected,
    Unavailable,
    Unsupported,
    NotApplicable,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Point {
    pub source: Source,
    pub object_number: usize,
    pub display_title: Option<String>,
    pub role: String,
    pub historical_count: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub points: Vec<Point>,
    pub coverage: std::collections::BTreeMap<Source, Coverage>,
}

impl std::fmt::Debug for Point {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Point")
            .field("source", &self.source)
            .field("object_number", &self.object_number)
            .field("role", &self.role)
            .field("historical_count", &self.historical_count)
            .finish_non_exhaustive()
    }
}
