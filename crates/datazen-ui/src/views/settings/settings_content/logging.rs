use super::*;
use crate::ui::button::KeyedButton;
use crate::views::settings::settings_ui::plain_row;
use crate::views::settings::settings_ui::{field_kit, select_trigger};

impl<'a, S: 'static> SettingsContent<'a, S> {
    pub(crate) fn native_log_level(
        mut self,
        level: datazen_ui_api::types::LogLevel,
        write_error: Option<El>,
    ) -> Self {
        self.native_log_level = Some((level, write_error));
        self
    }

    pub(crate) fn native_log_path(
        mut self,
        error: Option<El>,
        directory_error: Option<El>,
    ) -> Self {
        self.native_log_path = true;
        self.native_log_path_error = error;
        self.native_log_directory_error = directory_error;
        self
    }

    pub(crate) fn native_logging_unavailable(mut self) -> Self {
        self.native_logging_unavailable = true;
        self
    }

    crate::ui::setters! {
        pub(crate) native_startup_diagnostics: Option<El>;
    }

    /// The logging section.
    pub(super) fn logging_section(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut body =
            crate::ui::layout::stack("settings-section-logging", 20.0).child(section_title(
                k,
                layer,
                "settings-logging-title".to_owned(),
                t("settings.logging"),
                if self.native_log_level.is_some() || self.native_logging_unavailable {
                    Some(t("settings.nativeLogRestartNote"))
                } else {
                    None
                },
            ));

        if self.native_logging_unavailable {
            return body.child(
                text(t("settings.nativeLogSettingsUnavailable"))
                    .key("settings-logging-unavailable")
                    .role("status")
                    .wrap()
                    .color(k.c.text_muted),
            );
        }
        let Some((level, level_error)) = &self.native_log_level else {
            return body;
        };

        // The log level select (the labels are the capitalized
        // spellings, never translated).
        let options = LOG_LEVEL_OPTIONS.map(|value| {
            let mut chars = value.chars();
            let label = match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            };
            (value, label)
        });
        let select = self.field_select(
            Select::from_pairs("settings-log-level", options)
                .selected(level.as_str())
                .label(t("settings.logLevel")),
            SettingsSelect::LogLevel,
            |v| Some(SettingsField::LogLevel(v.to_owned())),
        );
        // React's selector fills the remainder of the 160px-label row;
        // the popup stays anchored to the same full-width trigger.
        let mut select_layer = Vec::new();
        let mut select_el = select_trigger(select, &field_kit(k), &mut select_layer);
        const TRIGGER: &str = "settings-log-level-trigger";
        let open = self.state.open_select == Some(SettingsSelect::LogLevel);
        if !open {
            if let Some(toggle) = &self.callbacks.on_select_toggle {
                let toggle = Rc::clone(toggle);
                // The original button opens on Return. Rune already handles
                // Space and Up/Down but leaves Return for app-owned controls.
                select_el = select_el.on_key(move |state: &mut S, event, tx| {
                    if event.key != Key::Enter
                        || event.mods != Mods::default()
                        || tx.focused() != Some(TRIGGER)
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        toggle(state, SettingsSelect::LogLevel);
                    }
                    true
                });
            }
        }
        if open {
            // Kit puts its listbox after the optional dismissal scrim. Keep
            // both and preserve their focus/choice handlers, but use the
            // reference's 4px gap and responsive minimum trigger width.
            // Theme affects paint, not how the native dropdown fits its field.
            if let Some(popup) = select_layer.pop() {
                let popup = match rune::memo::layout_with(TRIGGER, |rect| rect[2]) {
                    Some(width) if width > 0.0 => popup.w(width).min_w(width).max_w(width),
                    _ => popup,
                };
                select_layer.push(popup.anchored_fit(
                    TRIGGER,
                    rune::Side::Bottom,
                    rune::Align::Start,
                    4.0,
                ));
            }
        }
        layer.extend(select_layer);
        body = body.child(plain_row(
            k,
            "settings-log-level-row",
            t("settings.logLevel"),
            select_el,
        ));

        if let Some(error) = level_error {
            body = body.child(error.clone());
        }

        // Only the host's admitted path control and real picker are mounted.
        if self.native_log_path {
            if let (Some(read), Some(browse)) = (
                self.callbacks.log_path_edit.clone(),
                self.on_browse_log_path_tx.clone(),
            ) {
                let placeholder = self
                    .state
                    .native_log_path_route
                    .as_ref()
                    .and_then(|route| route.as_ref().ok())
                    .map(|path| path.default.as_str())
                    .unwrap_or_else(|| t("settings.logPathPlaceholder"));
                let lens = Rc::clone(&read);
                let mut path = PathInput::new("settings-log-path", &self.state.log_path_edit)
                    .placeholder(placeholder)
                    .on_browse_tx(move |s: &mut S, tx| browse(s, tx))
                    .on_edit(move |s: &mut S| lens(s));
                if let Some(update) = self.callbacks.on_update_field.clone() {
                    path = path.on_change(move |s: &mut S, _tx| {
                        let value = read(s).text.clone();
                        update(s, SettingsField::LogPath(value));
                    });
                }
                body = body.child(plain_row(
                    k,
                    "settings-log-path-row",
                    t("settings.logPath"),
                    path.build(self.dark),
                ));
                if let Some(error) = &self.native_log_path_error {
                    body = body.child(error.clone());
                }
            }
        }

        // The View Logs button (`variant="secondary"` → Outline) only
        // renders when the host has a current directory it can reveal.
        if let Some(f) = &self.callbacks.on_open_log_dir {
            let f = Rc::clone(f);
            let view_logs =
                crate::ui::button::regular(t("common.viewLogs"), ButtonVariant::Outline)
                    .on_press(move |s: &mut S| f(s));
            body = body.child(
                crate::ui::layout::full_row("settings-view-logs")
                    .gap(12.0)
                    .child(view_logs.build_keyed(k, "settings-view-logs-button")),
            );
        }
        if let Some(error) = &self.native_log_directory_error {
            body = body.child(error.clone());
        }

        body
    }
}
