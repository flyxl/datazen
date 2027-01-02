
use std::collections::BTreeMap;

use crate::support::value_presentation::column_presentation::ColumnSourceBase;
use crate::support::value_presentation::contracts::ColumnPresentationOverride;
use crate::support::value_presentation::presentation_plan::{
    column_override_key, ValuePresentationSnapshot,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnPresentationSessionState {
    pub overrides: BTreeMap<String, ColumnPresentationOverride>,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionSubscription {
    token: u64,
}

struct Listener {
    token: u64,
    callback: Box<dyn Fn()>,
}

#[derive(Default)]
pub struct ColumnPresentationSession {
    overrides: BTreeMap<String, ColumnPresentationOverride>,
    revision_counter: u64,
    listeners: Vec<Listener>,
    next_token: u64,
}

impl ColumnPresentationSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> ColumnPresentationSessionState {
        ColumnPresentationSessionState {
            overrides: self.overrides.clone(),
            revision: self.revision_counter,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision_counter
    }

    pub fn subscribe(&mut self, callback: Box<dyn Fn()>) -> SessionSubscription {
        self.next_token += 1;
        let token = self.next_token;
        self.listeners.push(Listener { token, callback });
        SessionSubscription { token }
    }

    pub fn unsubscribe(&mut self, handle: SessionSubscription) {
        self.listeners
            .retain(|listener| listener.token != handle.token);
    }

    pub fn set_column_override(
        &mut self,
        source: ColumnSourceBase<'_>,
        column_name: &str,
        override_value: &ColumnPresentationOverride,
    ) {
        let key = column_override_key(&source.with_column(column_name));
        if matches!(override_value, ColumnPresentationOverride::Inherit) {
            if !self.overrides.contains_key(&key) {
                return;
            }
            self.overrides.remove(&key);
            self.changed();
            return;
        }
        self.overrides.insert(key, override_value.clone());
        self.changed();
    }

    pub fn clear_column_override(&mut self, source: ColumnSourceBase<'_>, column_name: &str) {
        self.set_column_override(source, column_name, &ColumnPresentationOverride::Inherit);
    }

    pub fn apply_session_column_overrides(
        &self,
        mut snapshot: ValuePresentationSnapshot,
    ) -> ValuePresentationSnapshot {
        if self.revision_counter != 0 && !self.overrides.is_empty() {
            for (key, value) in &self.overrides {
                snapshot.overrides.insert(key.clone(), value.clone());
            }
            snapshot.revision += self.revision_counter;
        }
        snapshot
    }

    fn changed(&mut self) {
        self.revision_counter += 1;
        let listeners = std::mem::take(&mut self.listeners);
        for Listener { callback, .. } in &listeners {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
        }
        self.listeners = listeners;
    }
}
