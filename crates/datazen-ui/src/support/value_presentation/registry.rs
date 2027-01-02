
use std::rc::Rc;

use crate::support::value_presentation::contracts::ValuePresentationContribution;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistrationHandle {
    token: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubscriptionHandle {
    token: u64,
}

struct Registration {
    id: String,
    token: u64,
    contribution: Rc<dyn ValuePresentationContribution>,
}

struct Listener {
    token: u64,
    callback: Box<dyn Fn()>,
}

#[derive(Default)]
pub struct ValuePresentationRegistry {
    registrations: Vec<Registration>,
    listeners: Vec<Listener>,
    revision_counter: u64,
    next_token: u64,
}

impl ValuePresentationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        contribution: Rc<dyn ValuePresentationContribution>,
    ) -> Result<RegistrationHandle, String> {
        let id = contribution.id().to_string();
        if self
            .registrations
            .iter()
            .any(|registration| registration.id == id)
        {
            return Err(format!(
                "[ValuePresentationRegistry] duplicate contribution id '{id}': \
                 a value presentation with this id is already registered; \
                 unregister it first — registration never overwrites"
            ));
        }
        self.next_token += 1;
        let token = self.next_token;
        self.registrations.push(Registration {
            id,
            token,
            contribution,
        });
        self.changed();
        Ok(RegistrationHandle { token })
    }

    pub fn unregister(&mut self, id: &str) {
        if let Some(position) = self
            .registrations
            .iter()
            .position(|registration| registration.id == id)
        {
            self.registrations.remove(position);
            self.changed();
        }
    }

    pub fn release(&mut self, handle: RegistrationHandle) {
        if let Some(position) = self
            .registrations
            .iter()
            .position(|registration| registration.token == handle.token)
        {
            self.registrations.remove(position);
            self.changed();
        }
    }

    pub fn get(&self, id: &str) -> Option<Rc<dyn ValuePresentationContribution>> {
        self.registrations
            .iter()
            .find(|registration| registration.id == id)
            .map(|registration| Rc::clone(&registration.contribution))
    }

    pub fn list(&self) -> Vec<Rc<dyn ValuePresentationContribution>> {
        self.registrations
            .iter()
            .map(|registration| Rc::clone(&registration.contribution))
            .collect()
    }

    pub fn subscribe(&mut self, callback: Box<dyn Fn()>) -> SubscriptionHandle {
        self.next_token += 1;
        let token = self.next_token;
        self.listeners.push(Listener { token, callback });
        SubscriptionHandle { token }
    }

    pub fn unsubscribe(&mut self, handle: SubscriptionHandle) {
        self.listeners
            .retain(|listener| listener.token != handle.token);
    }

    pub fn revision(&self) -> u64 {
        self.revision_counter
    }

    fn changed(&mut self) {
        self.revision_counter += 1;
        let listeners: Vec<Listener> = std::mem::take(&mut self.listeners);
        for Listener { callback, .. } in &listeners {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
            if result.is_err() {
            }
        }
        self.listeners = listeners;
    }
}
