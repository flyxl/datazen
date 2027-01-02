use datazen_ui_api::{
    ports::{
        EditorPreferenceChange, EditorPreferenceStatus, EditorPreferenceValues, EditorPreferences,
        LanguagePreferencePhase as Phase,
    },
    EditorFontFamily, NativeEditorCompletionQuotePolicy, Setting, SqlSyntaxTheme,
    MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};
use serde::{Deserialize, Serialize};

enum State {
    Unloaded,
    Reading,
    Ready,
    Saving(EditorPreferenceChange),
    ReadFailed,
    WriteFailed,
}

pub(super) struct EditorPreference {
    observed: Option<EditorPreferenceValues>,
    state: State,
    serial: u64,
}

impl Default for EditorPreference {
    fn default() -> Self {
        Self {
            observed: None,
            state: State::Unloaded,
            serial: 0,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Update<'a> {
    organization_id: &'a str,
    principal_id: &'a str,
    change: &'a EditorPreferenceChange,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    organization_id: String,
    principal_id: String,
    values: EditorPreferenceValues,
    changed: bool,
}

impl EditorPreference {
    pub(super) fn status(&self, current_login: bool) -> EditorPreferenceStatus {
        let phase = if !current_login {
            Phase::ReadFailed
        } else {
            match self.state {
                State::Unloaded | State::Reading => Phase::Reading,
                State::Ready => Phase::Ready,
                State::Saving(_) => Phase::Saving,
                State::ReadFailed => Phase::ReadFailed,
                State::WriteFailed => Phase::WriteFailed,
            }
        };
        let Some(raw) = self.observed.as_ref().filter(|_| current_login) else {
            return EditorPreferenceStatus {
                observed: None,
                login_current: current_login,
                phase,
                font_size_known: false,
                font_family_known: false,
                syntax_theme_known: false,
                quote_policy_known: false,
            };
        };
        let mut preferences = EditorPreferences::default();
        let font_size_known =
            (MIN_EDITOR_FONT_SIZE..=MAX_EDITOR_FONT_SIZE).contains(&raw.editor_font_size);
        if font_size_known {
            preferences.font_size = raw.editor_font_size;
        }
        let family = EditorFontFamily::from_css_family(&raw.editor_font_family);
        preferences.font_family = family.unwrap_or_default();
        let theme = raw.sql_syntax_theme.as_deref().map(SqlSyntaxTheme::from_id);
        let syntax_theme_known = theme.is_none_or(|theme| theme.is_some());
        preferences.syntax_theme = theme.flatten().unwrap_or_default();
        let quote =
            NativeEditorCompletionQuotePolicy::from_wire(&raw.editor_completion_quote_policy);
        preferences.quote_policy = quote.unwrap_or_default();
        preferences.include_table_prefix = raw.editor_completion_include_table_prefix;
        EditorPreferenceStatus {
            observed: Some(preferences),
            login_current: current_login,
            phase,
            font_size_known,
            font_family_known: family.is_some(),
            syntax_theme_known,
            quote_policy_known: quote.is_some(),
        }
    }

    pub(super) fn begin_read(&mut self) -> Option<u64> {
        if matches!(self.state, State::Reading | State::Saving(_)) {
            return None;
        }
        self.serial = self.serial.checked_add(1)?;
        self.state = State::Reading;
        Some(self.serial)
    }

    pub(super) fn begin_write(
        &mut self,
        setting: Setting,
        organization: &str,
        principal: &str,
    ) -> Option<(u64, String)> {
        if !matches!(self.state, State::Ready)
            || setting.validate().is_err()
            || organization.is_empty()
            || principal.is_empty()
        {
            return None;
        }
        let values = self.observed.as_ref()?;
        let change = match setting {
            Setting::EditorFontSize { points } => EditorPreferenceChange::FontSize {
                expected: values.editor_font_size,
                requested: points,
            },
            Setting::EditorFontFamily { family } => EditorPreferenceChange::FontFamily {
                expected: values.editor_font_family.clone(),
                requested: family,
            },
            Setting::SqlSyntaxTheme { theme } => EditorPreferenceChange::SyntaxTheme {
                expected: values.sql_syntax_theme.clone(),
                requested: theme,
            },
            Setting::EditorCompletionQuotePolicy { policy } => {
                EditorPreferenceChange::QuotePolicy {
                    expected: values.editor_completion_quote_policy.clone(),
                    requested: policy,
                }
            }
            Setting::EditorCompletionIncludeTablePrefix { enabled } => {
                EditorPreferenceChange::IncludeTablePrefix {
                    expected: values.editor_completion_include_table_prefix,
                    requested: enabled,
                }
            }
            _ => return None,
        };
        let body = serde_json::to_string(&Update {
            organization_id: organization,
            principal_id: principal,
            change: &change,
        })
        .ok()?;
        self.serial = self.serial.checked_add(1)?;
        self.state = State::Saving(change);
        Some((self.serial, body))
    }

    pub(super) fn finish(
        &mut self,
        serial: u64,
        result: Result<Vec<u8>, ()>,
        organization: &str,
        principal: &str,
        current_login: bool,
    ) -> Option<bool> {
        if self.serial != serial {
            return None;
        }
        let receipt = result
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Receipt>(&bytes).ok())
            .filter(|receipt| {
                current_login
                    && receipt.organization_id == organization
                    && receipt.principal_id == principal
            });
        let (valid, failure) = match (&self.state, receipt.as_ref()) {
            (State::Reading, reply) => {
                (reply.is_some_and(|reply| !reply.changed), State::ReadFailed)
            }
            (State::Saving(change), reply) => (
                reply.is_some_and(|reply| {
                    change.confirms(&reply.values)
                        && self
                            .observed
                            .as_ref()
                            .is_some_and(|old| reply.changed != change.confirms(old))
                }),
                State::WriteFailed,
            ),
            _ => return None,
        };
        if !current_login {
            self.observed = None;
        }
        if !valid {
            self.state = failure;
            return Some(false);
        }
        let previous = self.status(true).observed.unwrap_or_default();
        self.observed = receipt.map(|reply| reply.values);
        self.state = State::Ready;
        let next = self.status(true).observed.unwrap_or_default();
        Some(
            previous.quote_policy != next.quote_policy
                || previous.include_table_prefix != next.include_table_prefix,
        )
    }
}

#[cfg(test)]
mod tests;
