use datazen_ui_api::ports::ConnectionDriverCatalogStatus as Status;
use std::collections::BTreeMap;

#[derive(Default)]
pub(in crate::app) enum CreationCatalog {
    #[default]
    Closed,
    Loading(u64),
    Ready(u64, BTreeMap<String, Option<u16>>),
    Failed,
}

impl CreationCatalog {
    pub(in crate::app) fn begin(&mut self, epoch: Option<u64>) -> bool {
        let Some(epoch) = epoch else {
            *self = Self::Closed;
            return false;
        };
        if matches!(self, Self::Loading(active) | Self::Ready(active, _) if *active == epoch) {
            return false;
        }
        *self = Self::Loading(epoch);
        true
    }

    pub(in crate::app) fn finish(
        &mut self,
        epoch: u64,
        result: Result<BTreeMap<String, Option<u16>>, String>,
    ) -> bool {
        if !matches!(self, Self::Loading(active) if *active == epoch) {
            return false;
        }
        *self = match result {
            Ok(ports) => Self::Ready(epoch, ports),
            Err(_) => Self::Failed,
        };
        true
    }

    pub(in crate::app) fn status(&self) -> Status {
        match self {
            Self::Loading(_) => Status::Loading,
            Self::Ready(..) => Status::Ready,
            Self::Closed | Self::Failed => Status::Failed,
        }
    }

    pub(in crate::app) fn ports(&self) -> Option<&BTreeMap<String, Option<u16>>> {
        match self {
            Self::Ready(_, ports) => Some(ports),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
