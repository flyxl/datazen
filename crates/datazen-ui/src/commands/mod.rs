//! Typed payloads for the UI. Driver operations use
//! [`datazen_ui_api::DesktopAdapter::execute_driver_command`].

pub mod ai;
pub mod artifact;
pub mod history;
pub mod schema_diff;
#[cfg(test)]
mod tunnel;
