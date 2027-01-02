
use super::*;

impl datazen_ui_api::ports::PreferencesPort for WebAdapter {
    fn read_async_editor_preferences(&self) -> Option<datazen_ui_api::ports::EditorPreferenceStatus> {
        Some(self.confirmed_editor_status())
    }

    fn refresh_async_editor_preferences(&mut self) {
        self.refresh_editor_values();
    }

    fn begin_async_editor_preference(&mut self, setting: datazen_ui_api::Setting) -> bool {
        self.write_editor_value(setting)
    }

    fn read_ui_editor_preferences(&self) -> Option<datazen_ui_api::ports::EditorPreferences> {
        Some(self.confirmed_editor_status().observed.unwrap_or_default())
    }

    fn read_async_language_preference(
        &self,
    ) -> Option<datazen_ui_api::ports::LanguagePreferenceStatus> {
        Some(self.mailbox.language.borrow().status())
    }

    fn refresh_async_language_preference(&mut self) {
        let Some(serial) = self.mailbox.language.borrow_mut().begin_read() else {
            return;
        };
        self.request_language_preference("readBuiltinLanguage", JsValue::UNDEFINED, serial);
    }

    fn begin_async_language_preference(&mut self, locale: datazen_ui_api::BuiltinLanguage) -> bool {
        let (serial, argument) = {
            let mut preference = self.mailbox.language.borrow_mut();
            let Some((serial, expected)) = preference.begin_write(locale) else {
                return false;
            };
            let object = Object::new();
            let valid = Reflect::set(&object, &"expected".into(), &expected.into()).ok()
                == Some(true)
                && Reflect::set(&object, &"language".into(), &locale.code().into()).ok()
                    == Some(true);
            (serial, valid.then(|| object.into()))
        };
        if let Some(argument) = argument {
            self.request_language_preference("writeBuiltinLanguage", argument, serial);
        } else if self
            .mailbox
            .language
            .borrow_mut()
            .finish(serial, Err(UNAVAILABLE.into()))
        {
            self.mailbox
                .push(AdapterDelivery::LanguagePreferenceUpdated);
        }
        true
    }

    fn write_ui_setting(&mut self, setting: datazen_ui_api::Setting) -> Result<(), String> {
        if matches!(setting, datazen_ui_api::Setting::BuiltinLanguage { .. }) {
            return Err("Language must be saved through its confirmed Web preference.".into());
        }
        if matches!(setting,
            datazen_ui_api::Setting::EditorFontSize { .. }
            | datazen_ui_api::Setting::EditorFontFamily { .. }
            | datazen_ui_api::Setting::SqlSyntaxTheme { .. }
            | datazen_ui_api::Setting::EditorCompletionQuotePolicy { .. }
            | datazen_ui_api::Setting::EditorCompletionIncludeTablePrefix { .. }
        ) {
            return Err("Editor settings must be saved through their confirmed Web preference.".into());
        }
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl WebAdapter {
    fn request_language_preference(&self, operation: &'static str, argument: JsValue, serial: u64) {
        let mailbox = self.mailbox.clone();
        self.enqueue_value(operation, argument, move |result| {
            let current = mailbox.language.borrow_mut().finish(
                serial,
                result.and_then(|reply| reply.as_string().ok_or(UNAVAILABLE.into())),
            );
            current.then_some(AdapterDelivery::LanguagePreferenceUpdated)
        });
    }
}
