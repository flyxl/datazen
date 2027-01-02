
use super::{StructureCapabilities, StructureCapabilityFlag};

pub use super::is_control_enabled::is_control_enabled;

pub const CONTROL_DISABLED_KEY: &str = "structEditor.capDisabled";

pub fn control_disabled_key(_control: StructureCapabilityFlag) -> &'static str {
    CONTROL_DISABLED_KEY
}

pub fn cap_enabled(caps: Option<&StructureCapabilities>, control: StructureCapabilityFlag) -> bool {
    let Some(caps) = caps else {
        return false;
    };
    is_control_enabled(caps, control)
}
