use super::*;
use datazen_ui_api::{ports::EditorPreferenceStatus, Setting};

impl WebAdapter {
    pub(super) fn confirmed_editor_status(&self) -> EditorPreferenceStatus {
        self.mailbox
            .editor
            .borrow()
            .status(self.settings_identity.current())
    }

    pub(super) fn refresh_editor_values(&mut self) {
        if !self.settings_identity.current() {
            return;
        }
        let Some(serial) = self.mailbox.editor.borrow_mut().begin_read() else {
            return;
        };
        self.request_editor_values("readEditorPreferences", JsValue::UNDEFINED, serial);
    }

    pub(super) fn write_editor_value(&mut self, setting: Setting) -> bool {
        let identity = &self.settings_identity;
        if !identity.current() {
            return false;
        }
        let Some((serial, body)) = self.mailbox.editor.borrow_mut().begin_write(
            setting,
            &identity.organization_id,
            &identity.principal_id,
        ) else {
            return false;
        };
        self.request_editor_values("mutateEditorPreference", body.into(), serial);
        true
    }

    fn request_editor_values(&self, operation: &'static str, argument: JsValue, serial: u64) {
        let identity = self.settings_identity.clone();
        let mailbox = self.mailbox.clone();
        self.enqueue_raw(operation, argument, move |result| {
            let current = identity.current();
            let reply = result
                .map_err(|_| ())
                .and_then(|reply| read_reply_bytes(reply).map_err(|_| ()));
            let completed = mailbox.editor.borrow_mut().finish(
                serial,
                reply,
                &identity.organization_id,
                &identity.principal_id,
                current,
            );
            completed.map(
                |completion_changed| AdapterDelivery::EditorPreferencesUpdated {
                    completion_changed,
                },
            )
        });
    }
}
