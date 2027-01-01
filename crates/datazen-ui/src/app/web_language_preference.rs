//! The Web adapter owns one raw server-confirmed setting and one pending
//! operation. The mounted shared UI only reads the small status projection.

use datazen_ui_api::{
    ports::{LanguagePreferencePhase as Phase, LanguagePreferenceStatus},
    BuiltinLanguage,
};

enum State {
    Unloaded,
    Reading,
    Ready,
    Saving(BuiltinLanguage),
    ReadFailed,
    WriteFailed,
}

pub(super) struct LanguagePreference {
    observed: Option<String>,
    state: State,
    serial: u64,
}

impl Default for LanguagePreference {
    fn default() -> Self {
        Self {
            observed: None,
            state: State::Unloaded,
            serial: 0,
        }
    }
}

impl LanguagePreference {
    pub(super) fn status(&self) -> LanguagePreferenceStatus {
        let phase = match self.state {
            State::Unloaded | State::Reading => Phase::Reading,
            State::Ready => Phase::Ready,
            State::Saving(_) => Phase::Saving,
            State::ReadFailed => Phase::ReadFailed,
            State::WriteFailed => Phase::WriteFailed,
        };
        LanguagePreferenceStatus {
            observed: self
                .observed
                .as_deref()
                .and_then(BuiltinLanguage::from_code),
            phase,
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

    /// Ready is the only writeable phase. An unknown/custom stored raw
    /// locale is still the precise expected value, not the UI fallback.
    pub(super) fn begin_write(&mut self, locale: BuiltinLanguage) -> Option<(u64, &str)> {
        if !matches!(self.state, State::Ready) {
            return None;
        }
        let expected = self.observed.as_deref()?;
        if expected == locale.code() {
            return None; // a same-value selection must not write
        }
        self.serial = self.serial.checked_add(1)?;
        self.state = State::Saving(locale);
        Some((self.serial, expected))
    }

    pub(super) fn finish(&mut self, serial: u64, result: Result<String, String>) -> bool {
        if self.serial != serial {
            return false;
        }
        self.state = match (&self.state, result) {
            (State::Reading, Ok(value)) => {
                self.observed = Some(value);
                State::Ready
            }
            (State::Reading, Err(_)) => State::ReadFailed,
            (State::Saving(locale), Ok(value)) if value == locale.code() => {
                self.observed = Some(value);
                State::Ready
            }
            (State::Saving(_), _) => State::WriteFailed,
            _ => return false,
        };
        true
    }
}

#[cfg(test)]
mod tests;
