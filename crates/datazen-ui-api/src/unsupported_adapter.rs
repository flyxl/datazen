//! Unsupported desktop adapter and its common fixed refusal.

use crate::{ConnectionProfile, DesktopAdapter};

/// The fixed error an unwired desktop adapter answers with. The UI displays
/// this sentence verbatim next to the data it falls back to.
pub const DESKTOP_NOT_IMPLEMENTED: &str = "not implemented in the desktop adapter yet";

/// Adapter for a shell with no real host. Unsupported synchronous operations
/// return the fixed refusal instead of providing sample data.
pub struct UnimplementedAdapter;

crate::default_desktop_ports!(UnimplementedAdapter);

impl crate::ports::ConnectionPort for UnimplementedAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl crate::ports::TablePort for UnimplementedAdapter {}

impl DesktopAdapter for UnimplementedAdapter {}
