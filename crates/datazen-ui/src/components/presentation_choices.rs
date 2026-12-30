//! Options shared by the column dialog and the global presentation settings.
use crate::i18n::t;
use crate::support::value_presentation::{
    timestamp_config::{FormatSerde, TimestampInterpretation, UnixUnitSerde},
    timestamp_format::TimeZoneSpec,
};
use crate::ui::select::Select;

pub(crate) type Options = &'static [(&'static str, &'static str)];

/// Typed menu values shared by the rule and settings forms.
pub(crate) trait MenuValue: Copy + 'static {
    const ENTRIES: Options;
    fn wire(self) -> &'static str;
    fn parse(wire: &str) -> Option<Self>;
}

impl MenuValue for FormatSerde {
    const ENTRIES: Options = FORMATS;
    fn wire(self) -> &'static str {
        self.as_wire()
    }
    fn parse(wire: &str) -> Option<Self> {
        Self::from_str(wire)
    }
}

impl From<&TimeZoneSpec> for TimeZoneKindChoice {
    fn from(zone: &TimeZoneSpec) -> Self {
        match zone {
            TimeZoneSpec::Local => Self::Local,
            TimeZoneSpec::Utc => Self::Utc,
            TimeZoneSpec::Iana { .. } => Self::Iana,
        }
    }
}

impl From<InterpretationChoice> for TimestampInterpretation {
    fn from(choice: InterpretationChoice) -> Self {
        use InterpretationChoice::*;
        match choice {
            Native => Self::Native,
            Text => Self::Text,
            UnixSeconds => Self::Unix {
                unit: UnixUnitSerde::Seconds,
            },
            UnixMilliseconds => Self::Unix {
                unit: UnixUnitSerde::Milliseconds,
            },
        }
    }
}

impl From<&TimestampInterpretation> for InterpretationChoice {
    fn from(value: &TimestampInterpretation) -> Self {
        use TimestampInterpretation::*;
        match value {
            Native => Self::Native,
            Text => Self::Text,
            Unix {
                unit: UnixUnitSerde::Seconds,
            } => Self::UnixSeconds,
            Unix {
                unit: UnixUnitSerde::Milliseconds,
            } => Self::UnixMilliseconds,
        }
    }
}

impl From<Option<&TimeZoneSpec>> for SourceTimeZoneChoice {
    fn from(zone: Option<&TimeZoneSpec>) -> Self {
        match zone {
            None => Self::None,
            Some(TimeZoneSpec::Iana { .. }) => Self::Iana,
            Some(TimeZoneSpec::Local) => Self::Local,
            Some(TimeZoneSpec::Utc) => Self::Utc,
        }
    }
}

impl SourceTimeZoneChoice {
    pub(crate) fn spec(self, name: &str) -> Option<TimeZoneSpec> {
        match self {
            Self::None => None,
            Self::Local => Some(TimeZoneSpec::Local),
            Self::Utc => Some(TimeZoneSpec::Utc),
            Self::Iana => Some(time_zone_spec(TimeZoneKindChoice::Iana, name)),
        }
    }
}

/// Keep the stored spelling, menu order and translated label together.
macro_rules! choices {
    ($name:ident { $($variant:ident => $value:literal, $label:literal;)+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant,)+ }

        impl MenuValue for $name {
            const ENTRIES: Options = Self::OPTIONS;
            fn wire(self) -> &'static str { self.as_wire() }
            fn parse(wire: &str) -> Option<Self> { Self::from_wire(wire) }
        }

        impl $name {
            pub(crate) const OPTIONS: Options = &[$(($value, $label),)+];

            pub fn as_wire(self) -> &'static str {
                match self { $(Self::$variant => $value,)+ }
            }

            pub fn from_wire(value: &str) -> Option<Self> {
                match value { $($value => Some(Self::$variant),)+ _ => None }
            }

            pub fn from_str(value: &str) -> Option<Self> {
                Self::from_wire(value)
            }
        }
    };
}

choices!(InterpretationChoice {
    Native => "native", "settings.valuePresentation.preview.source.native";
    UnixSeconds => "unix-seconds", "settings.valuePresentation.preview.source.unix-seconds";
    UnixMilliseconds => "unix-milliseconds", "settings.valuePresentation.preview.source.unix-milliseconds";
    Text => "text", "settings.valuePresentation.preview.source.text";
});

choices!(TimeZoneKindChoice {
    Local => "local", "settings.valuePresentation.timeZone.local";
    Utc => "utc", "settings.valuePresentation.timeZone.utc";
    Iana => "iana", "settings.valuePresentation.timeZone.iana";
});

choices!(SourceTimeZoneChoice {
    None => "none", "settings.valuePresentation.rules.editor.sourceTimeZone.none";
    Local => "local", "settings.valuePresentation.timeZone.local";
    Utc => "utc", "settings.valuePresentation.timeZone.utc";
    Iana => "iana", "settings.valuePresentation.timeZone.iana";
});

choices!(PatternMode {
    Exact => "exact", "settings.valuePresentation.rules.editor.exact";
    Regex => "regex", "settings.valuePresentation.rules.editor.regex";
});

pub(crate) const FORMATS: Options = &[
    (
        FormatSerde::Iso.as_wire(),
        "settings.valuePresentation.format.iso",
    ),
    (
        FormatSerde::IsoTz.as_wire(),
        "settings.valuePresentation.format.iso-tz",
    ),
    (
        FormatSerde::Locale.as_wire(),
        "settings.valuePresentation.format.locale",
    ),
];

pub(crate) fn select<V: MenuValue>(key: &str, current: V) -> Select {
    Select::from_pairs(
        key,
        V::ENTRIES.iter().map(|&(wire, label)| (wire, t(label))),
    )
    .selected(current.wire())
}

pub fn time_zone_spec(kind: TimeZoneKindChoice, iana_name: &str) -> TimeZoneSpec {
    match kind {
        TimeZoneKindChoice::Iana => TimeZoneSpec::Iana {
            name: iana_name.trim().to_owned(),
        },
        TimeZoneKindChoice::Local => TimeZoneSpec::Local,
        TimeZoneKindChoice::Utc => TimeZoneSpec::Utc,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_and_rule_pickers_round_trip_the_persisted_names() {
        for &(wire, _) in FORMATS {
            let format = FormatSerde::from_str(wire).unwrap();
            assert_eq!(serde_json::json!(format), wire);
        }
        for &(wire, _) in InterpretationChoice::OPTIONS {
            assert_eq!(
                InterpretationChoice::from_wire(wire).unwrap().as_wire(),
                wire
            );
        }
        for &(wire, _) in TimeZoneKindChoice::OPTIONS {
            assert_eq!(TimeZoneKindChoice::from_wire(wire).unwrap().as_wire(), wire);
            assert_eq!(
                SourceTimeZoneChoice::from_str(wire).unwrap().as_wire(),
                wire
            );
        }
        assert_eq!(
            SourceTimeZoneChoice::from_wire("none"),
            Some(SourceTimeZoneChoice::None)
        );
        assert_eq!(TimeZoneKindChoice::from_wire("none"), None);
        assert_eq!(FormatSerde::from_str("iso-tz "), None);
    }
}
