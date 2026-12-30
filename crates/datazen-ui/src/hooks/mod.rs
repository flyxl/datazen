//! UI event handlers and the state they share across views.

pub mod confirm_dialog;
pub mod use_ai_keyboard;
pub mod use_column_resize;
pub mod use_column_stats;
/// T341a: the host-side alias for the single i18n hook (the table
/// face + `{param}` interpolation).
pub mod use_i18n;
/// T384: the OS detection hook (the user-agent parse, the probe
/// cache, the synchronous first frame; absorbed `Platform` from the
/// sql_editor_context_menu carry).
pub mod use_platform;
// T445: the host presentation pipeline wiring hook (the registry
// revision + the cache-key-only plan memo over T157's builder).
pub(crate) mod use_value_presentation;
