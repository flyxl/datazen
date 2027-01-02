
use crate::{ConnectionProfile, DesktopAdapter};

pub const DESKTOP_NOT_IMPLEMENTED: &str = "not implemented in the desktop adapter yet";

pub struct UnimplementedAdapter;

crate::default_desktop_ports!(UnimplementedAdapter);

impl crate::ports::ConnectionPort for UnimplementedAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl crate::ports::TablePort for UnimplementedAdapter {}

impl DesktopAdapter for UnimplementedAdapter {}
