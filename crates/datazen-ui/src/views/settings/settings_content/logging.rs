use super::*;
use crate::ui::button::KeyedButton;
use crate::ui::kit::KitBorder;
use crate::views::settings::settings_ui::plain_row;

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
        let mirror = &self.state.mirror;
        let mut body =
            crate::ui::layout::stack("settings-section-logging", 20.0).child(section_title(
                k,
                layer,
                "settings-logging-title".to_owned(),
                t("settings.logging"),
                if self.native_log_level.is_some() || self.native_logging_unavailable {
                    Some(t("settings.nativeLogRestartNote"))
                } else if self.native_startup_diagnostics.is_none() {
                    Some(t("settings.logRestartNote"))
                } else {
                    None
                },
            ));

        if self.native_logging_unavailable {
            body = body.child(
                text(t("settings.nativeLogSettingsUnavailable"))
                    .key("settings-logging-unavailable")
                    .role("status")
                    .wrap()
                    .color(k.c.text_muted),
            );
        }
        if self.native_logging_unavailable
            || (self.native_log_level.is_none() && self.native_startup_diagnostics.is_some())
        {
            return body;
        }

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
        let current = self
            .native_log_level
            .as_ref()
            .map(|(level, _)| level.as_str())
            .unwrap_or(mirror.log_level.as_str());
        let select = self.field_select(
            Select::from_pairs("settings-log-level", options)
                .selected(current)
                .label(t("settings.logLevel")),
            SettingsSelect::LogLevel,
            |v| Some(SettingsField::LogLevel(v.to_owned())),
        );
        // React's selector fills the remainder of the 160px-label row;
        // the popup stays anchored to the same full-width trigger.
        let mut field = k.clone();
        field.elevation = field.elevation.with_input(Vec::<rune::Shadow>::new());
        field.elevation.button_neutral.clear();
        field.ty.ui_compact = crate::ui::typography::BODY;
        field.c.icon_muted = k.c.text_faint;
        let mut select_layer = Vec::new();
        let mut select_el = select
            .build(&field, &mut select_layer)
            .h(36.0)
            .outlined(k, 9.0)
            .pl(3.0)
            .pr(8.0);
        const TRIGGER: &str = "settings-log-level-trigger";
        let native = self.native_log_level.is_some();
        let open = self.state.open_select == Some(SettingsSelect::LogLevel);
        if native && !open {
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
        if native && open {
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

        if let Some((_, error)) = &self.native_log_level {
            if let Some(error) = error {
                body = body.child(error.clone());
            }
        }

        // The log path input: the placeholder is the default path
        // (the `getLogPath` read) with the translated fallback.
        let show_log_path = self.native_log_level.is_none() || self.native_log_path;
        if show_log_path {
            if let Some(lens) = &self.callbacks.log_path_edit {
                let lens = Rc::clone(lens);
                let placeholder = self
                    .state
                    .default_log_path
                    .clone()
                    .unwrap_or_else(|| t("settings.logPathPlaceholder").to_owned());
                // The build gate requires SOME browse handler: the slot
                // when the host supplies one, a no-op otherwise (the
                // input stays editable; `pickPath` is the host's picker).
                let mut path = match self.on_browse_log_path_tx.clone() {
                    Some(f) => PathInput::new("settings-log-path", &self.state.log_path_edit)
                        .placeholder(placeholder)
                        .on_browse_tx(move |s: &mut S, tx| f(s, tx)),
                    None => match self.callbacks.on_browse_log_path.clone() {
                        Some(f) => PathInput::new("settings-log-path", &self.state.log_path_edit)
                            .placeholder(placeholder)
                            .on_browse(move |s: &mut S| f(s)),
                        None => PathInput::new("settings-log-path", &self.state.log_path_edit)
                            .placeholder(placeholder)
                            .on_browse(|_s: &mut S| {}),
                    },
                };
                path = path.on_edit(move |s: &mut S| lens(s));
                if self.native_log_path {
                    if let (Some(update), Some(read)) = (
                        &self.callbacks.on_update_field,
                        &self.callbacks.log_path_edit,
                    ) {
                        let update = Rc::clone(update);
                        let read = Rc::clone(read);
                        path = path.on_change(move |s: &mut S, _tx| {
                            let value = read(s).text.clone();
                            update(s, SettingsField::LogPath(value));
                        });
                    }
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
