use std::rc::Rc;

/// Browser-compatible key/value storage for dismissed preferences.
pub trait SessionLocalStorage {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&self, key: &str) -> Result<(), String>;
}

pub struct DismissPrefs {
    is_dismissed: Box<dyn Fn() -> bool>,
    set_dismissed: Box<dyn Fn()>,
    clear_dismissed: Box<dyn Fn()>,
}

impl DismissPrefs {
    pub fn is_dismissed(&self) -> bool {
        (self.is_dismissed)()
    }

    pub fn set_dismissed(&self) {
        (self.set_dismissed)()
    }

    pub fn clear_dismissed(&self) {
        (self.clear_dismissed)()
    }
}

pub fn create_dismiss_prefs(
    storage_key: String,
    storage: Rc<dyn SessionLocalStorage>,
) -> DismissPrefs {
    let read_key = storage_key.clone();
    let read_storage = storage.clone();
    let write_key = storage_key.clone();
    let write_storage = storage.clone();
    DismissPrefs {
        is_dismissed: Box::new(move || match read_storage.get(&read_key) {
            Ok(Some(value)) => value == "1",
            Ok(None) | Err(_) => false,
        }),
        set_dismissed: Box::new(move || {
            let _ = write_storage.set(&write_key, "1");
        }),
        clear_dismissed: Box::new(move || {
            let _ = storage.remove(&storage_key);
        }),
    }
}

#[cfg(test)]
mod tests;
