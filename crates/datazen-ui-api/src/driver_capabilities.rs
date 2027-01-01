use crate::connection_types::DriverCapabilities;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CapabilityAnswer {
        Unknown => "unknown",
        Supported => "true",
        Unsupported => "false",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCapabilitiesEntry {
    pub db_session_id: String,
    pub capabilities: Option<DriverCapabilities>,
}

pub fn has_schema_level(capabilities: Option<&DriverCapabilities>) -> CapabilityAnswer {
    let Some(capabilities) = capabilities else {
        return CapabilityAnswer::Unknown;
    };
    if capabilities.has_schema_level {
        CapabilityAnswer::Supported
    } else {
        CapabilityAnswer::Unsupported
    }
}

pub fn supports_offset(capabilities: Option<&DriverCapabilities>) -> CapabilityAnswer {
    let Some(capabilities) = capabilities else {
        return CapabilityAnswer::Unknown;
    };
    if capabilities.supports_offset {
        CapabilityAnswer::Supported
    } else {
        CapabilityAnswer::Unsupported
    }
}

pub fn capabilities_for_db_session(
    db_session_id: Option<&str>,
    entries: &[SessionCapabilitiesEntry],
) -> Option<DriverCapabilities> {
    let wanted = db_session_id?;
    if wanted.is_empty() {
        return None;
    }
    for entry in entries {
        if entry.db_session_id == wanted {
            return entry.capabilities;
        }
    }
    None
}

pub fn relation_schema_for(
    capabilities: Option<&DriverCapabilities>,
    schema: Option<&str>,
) -> Option<String> {
    if has_schema_level(capabilities) == CapabilityAnswer::Unsupported {
        return None;
    }
    schema
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
