use super::*;

pub(super) struct Identity {
    pub(super) organization_id: String,
    pub(super) principal_id: String,
    current: Function,
}

impl Identity {
    pub(super) fn new(organization_id: String, principal_id: String, current: Function) -> Self {
        Self {
            organization_id,
            principal_id,
            current,
        }
    }
    pub(super) fn current(&self) -> bool {
        !self.organization_id.is_empty()
            && !self.principal_id.is_empty()
            && self
                .current
                .call0(&JsValue::UNDEFINED)
                .ok()
                .and_then(|value| value.as_bool())
                == Some(true)
    }
}
