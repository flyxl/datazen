//! Settings vertical slice: domain vocabulary, repository boundary, and use cases.

pub mod application;
pub mod domain;
pub mod snippets;
pub mod editor_preferences;
pub mod value_presentation;

pub use application::{SettingsError, SettingsService};
pub use domain::{
    ExecutionSettings, MonitorEmailSettings, MonitorSettings, OnboardingState,
    PortableThemePreference, SettingsRepository, SettingsRepositoryError, SharedSettings,
    SqlFormatOptions, SqlSnippet, UserPreferences, ValuePresentationSettings,
};
