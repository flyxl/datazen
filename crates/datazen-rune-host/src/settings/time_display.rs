//! Private Native repository bridge for the narrow ISO Time Display slice.
//! The reader never repairs or persists anything. The compare-and-set edits
//! the same flat app settings file as every other Native settings writer.

use super::FileSettingsRepository;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[cfg(target_os = "linux")]
#[path = "time_display_linux.rs"]
mod disk;
#[cfg(target_os = "linux")]
use disk::Profile;
#[cfg(target_os = "linux")]
#[path = "time_display_authority.rs"]
pub(crate) mod authority;

const TIMESTAMP: &str = "datazen.timestamp";
// Pinned React's default is display zone local. With format "iso" it still
// emits UTC, not a local wall clock. Explicit utc is equally supported.
const OPTIONS: &str =
    r#"{"interpretation":{"kind":"native"},"format":"iso","displayTimeZone":{"kind":"local"}}"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TimeDisplayRefusal {
    Unavailable,
    Malformed,
    Ambiguous,
    Unsupported,
    Stale,
}

// Do not expose/log the raw entry or path. Exact entry bytes are the
// compare token; changes to unrelated settings are not conflicts.
#[derive(Clone)]
pub(crate) struct TimeDisplayPreference {
    #[cfg(target_os = "linux")]
    owner: Arc<Profile>,
    entry: Option<String>,
    enabled: bool,
}

impl TimeDisplayPreference {
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    #[cfg(target_os = "linux")]
    fn same_leaf(&self, other: &Self) -> bool {
        self.owner.same_owner(&other.owner) && self.entry == other.entry
    }
}

/// A process-memory marker, never persisted or reused while work retains it.
#[derive(Clone)]
pub(crate) struct TimeDisplayLease(Arc<()>, NonZeroU64);

impl TimeDisplayLease {
    pub(crate) fn epoch(&self) -> NonZeroU64 {
        self.1
    }
}

fn next_revision() -> Option<NonZeroU64> {
    // One namespace across authorities in this process. Never wrap or recycle
    // a number, even if the previous authority/profile was dropped.
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut current = NEXT.load(Ordering::Relaxed);
    loop {
        let next = current.checked_add(1)?;
        match NEXT.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(previous) => return NonZeroU64::new(previous),
            Err(actual) => current = actual,
        }
    }
}

/// The host owns one observation epoch for its active profile. Serialize
/// authoritative observations on the same owner that admits/publishes pages.
/// Observe a successful committed save/reread, never a draft or a stale
/// worker result. Retire on refusal, unverified owner or profile switch before
/// accepting more work. Existing attachment/read-epoch checks still apply.
#[derive(Default)]
pub(crate) struct TimeDisplayEpoch {
    active: Option<(TimeDisplayPreference, TimeDisplayLease)>,
}

impl TimeDisplayEpoch {
    pub(crate) fn observe(&mut self, observed: Result<&TimeDisplayPreference, TimeDisplayRefusal>) {
        let Ok(next) = observed else {
            self.retire();
            return;
        };
        if !next.enabled() {
            self.retire();
            return;
        }
        #[cfg(target_os = "linux")]
        if self
            .active
            .as_ref()
            .is_some_and(|(current, _)| current.same_leaf(next))
        {
            return;
        }
        self.active = next_revision().map(|id| (next.clone(), TimeDisplayLease(Arc::new(()), id)));
    }

    pub(crate) fn retire(&mut self) {
        self.active = None;
    }

    /// Capture along with the current attachment/read proofs before starting a read.
    pub(crate) fn lease(&self) -> Option<TimeDisplayLease> {
        self.active.as_ref().map(|(_, lease)| lease.clone())
    }

    /// Check again when admitting a result, including an already mounted result
    /// before reusing its proof. Observed Off→On or failure never revives it.
    pub(crate) fn owns(&self, expected: &TimeDisplayLease) -> bool {
        self.active
            .as_ref()
            .is_some_and(|(_, current)| Arc::ptr_eq(&current.0, &expected.0))
    }
}

impl FileSettingsRepository {
    /// Only an affirmative supported leaf permits presentation; any error
    /// must take the raw/disabled path. Never call this in a render loop.
    #[cfg(test)]
    pub(crate) fn time_display_preference(
        &self,
    ) -> Result<TimeDisplayPreference, TimeDisplayRefusal> {
        #[cfg(target_os = "linux")]
        {
            let profile = Arc::new(Profile::open(&self.path)?);
            self.read_pinned_time_display(&profile)
        }
        #[cfg(not(target_os = "linux"))]
        Err(TimeDisplayRefusal::Unavailable)
    }

    #[cfg(target_os = "linux")]
    fn read_pinned_time_display(
        &self,
        profile: &Arc<Profile>,
    ) -> Result<TimeDisplayPreference, TimeDisplayRefusal> {
        let _writer = Self::lock_writes().map_err(|_| TimeDisplayRefusal::Unavailable)?;
        let file = profile.read()?;
        Ok(Leaf::parse(file.text())?.snapshot(Arc::clone(profile)))
    }

    /// Use only for an explicit Save. Recheck the latest document and scope
    /// under the same lock as Native's other settings writers. This is an
    /// exact-leaf compare-and-set, not an ABA detector or a cross-process CAS.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn compare_and_set_time_display(
        &self,
        expected: &TimeDisplayPreference,
        enabled: bool,
    ) -> Result<TimeDisplayPreference, TimeDisplayRefusal> {
        let profile = Arc::new(Profile::open(&self.path)?);
        self.save_pinned_time_display(&profile, expected, enabled, || Ok(()))
    }

    #[cfg(target_os = "linux")]
    fn save_pinned_time_display(
        &self,
        profile: &Arc<Profile>,
        expected: &TimeDisplayPreference,
        enabled: bool,
        still_approved: impl Fn() -> Result<(), TimeDisplayRefusal>,
    ) -> Result<TimeDisplayPreference, TimeDisplayRefusal> {
        let _writer = Self::lock_writes().map_err(|_| TimeDisplayRefusal::Unavailable)?;
        if !expected.owner.same_owner(profile) {
            return Err(TimeDisplayRefusal::Stale);
        }
        still_approved()?;
        let file = profile.read()?;
        let leaf = Leaf::parse(file.text())?;
        if leaf.entry != expected.entry.as_deref() {
            return Err(TimeDisplayRefusal::Stale);
        }
        if leaf.enabled == enabled {
            still_approved()?;
            return Ok(leaf.snapshot(Arc::clone(profile)));
        }
        let updated = leaf.patch(file.text(), enabled);
        let confirmed = Leaf::parse(&updated)?.snapshot(Arc::clone(profile));
        profile.publish_checked(&file, &updated, still_approved)?;
        Ok(confirmed)
    }
}

// Serde validates the JSON, but values trip through RawValue rather than a
// Map<Value>. Thus unowned duplicate keys, number lexemes, member order and
// escaped strings survive literally. Only recognized keys are required unique.
struct Members<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Members<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;

        impl<'de> Visitor<'de> for Object {
            type Value = Members<'de>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut members = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    members.push(entry);
                }
                Ok(Members(members))
            }
        }

        d.deserialize_map(Object)
    }
}

impl<'a> Members<'a> {
    fn parse(text: &'a str) -> Result<Self, TimeDisplayRefusal> {
        serde_json::from_str(text).map_err(|_| TimeDisplayRefusal::Malformed)
    }

    fn get(&self, key: &str) -> Result<Option<&'a RawValue>, TimeDisplayRefusal> {
        let mut matches = self.0.iter().filter(|(name, _)| name == key);
        let first = matches.next().map(|(_, value)| *value);
        if matches.next().is_some() {
            return Err(TimeDisplayRefusal::Ambiguous);
        }
        Ok(first)
    }

    fn insertion(
        &self,
        text: &str,
        object: &str,
        target: AbsentSetting,
    ) -> Result<Patch, TimeDisplayRefusal> {
        let end = span(text, object)?.end;
        Ok(Patch::Insert {
            // Members parsed this exact slice as an object ending in '}'.
            position: end.checked_sub(1).ok_or(TimeDisplayRefusal::Malformed)?,
            comma: !self.0.is_empty(),
            target,
        })
    }
}

fn required<'a>(object: &Members<'a>, key: &str) -> Result<&'a str, TimeDisplayRefusal> {
    object
        .get(key)?
        .map(RawValue::get)
        .ok_or(TimeDisplayRefusal::Malformed)
}

fn scalar<'a, T: Deserialize<'a>>(text: &'a str) -> Result<T, TimeDisplayRefusal> {
    serde_json::from_str(text).map_err(|_| TimeDisplayRefusal::Malformed)
}

fn span(text: &str, child: &str) -> Result<Range<usize>, TimeDisplayRefusal> {
    let start = (child.as_ptr() as usize)
        .checked_sub(text.as_ptr() as usize)
        .ok_or(TimeDisplayRefusal::Malformed)?;
    let end = start
        .checked_add(child.len())
        .ok_or(TimeDisplayRefusal::Malformed)?;
    if text.get(start..end) != Some(child) {
        return Err(TimeDisplayRefusal::Malformed);
    }
    Ok(start..end)
}

enum Patch {
    Insert {
        position: usize,
        comma: bool,
        target: AbsentSetting,
    },
    ReplaceBool(Range<usize>),
}

#[derive(Clone, Copy)]
enum AbsentSetting {
    ValuePresentation,
    TimestampEntry,
}

struct Leaf<'a> {
    entry: Option<&'a str>,
    enabled: bool,
    patch: Patch,
}

impl<'a> Leaf<'a> {
    fn parse(text: &'a str) -> Result<Self, TimeDisplayRefusal> {
        let root = Members::parse(text)?;
        let Some(presentation) = root.get("valuePresentation")? else {
            return Ok(Self {
                entry: None,
                enabled: false,
                patch: root.insertion(
                    text,
                    text.trim_end_matches([' ', '\n', '\r', '\t']),
                    AbsentSetting::ValuePresentation,
                )?,
            });
        };
        let presentation = Members::parse(presentation.get())?;
        let version: f64 = scalar(required(&presentation, "version")?)?;
        if version != 1.0 {
            return Err(TimeDisplayRefusal::Unsupported);
        }
        require_empty(&presentation, "rules", '[', ']')?;
        require_empty(&presentation, "columnOverrides", '{', '}')?;
        let renderers = required(&presentation, "renderers")?;
        let members = Members::parse(renderers)?;
        let Some(entry) = members.get(TIMESTAMP)?.map(RawValue::get) else {
            return Ok(Self {
                entry: None,
                enabled: false,
                patch: members.insertion(text, renderers, AbsentSetting::TimestampEntry)?,
            });
        };
        let renderer = Members::parse(entry)?;
        let enabled = required(&renderer, "enabled")?;
        let current = scalar(enabled)?;
        validate_options(required(&renderer, "options")?)?;
        Ok(Self {
            entry: Some(entry),
            enabled: current,
            patch: Patch::ReplaceBool(span(text, enabled)?),
        })
    }

    #[cfg(target_os = "linux")]
    fn snapshot(&self, owner: Arc<Profile>) -> TimeDisplayPreference {
        TimeDisplayPreference {
            owner,
            entry: self.entry.map(str::to_owned),
            enabled: self.enabled,
        }
    }

    fn patch(&self, text: &str, desired: bool) -> String {
        let mut result = text.to_owned();
        let value = if desired { "true" } else { "false" };
        match &self.patch {
            Patch::ReplaceBool(range) => result.replace_range(range.clone(), value),
            &Patch::Insert {
                position,
                comma,
                target,
            } => {
                let entry = format!(r#""{TIMESTAMP}":{{"enabled":{value},"options":{OPTIONS}}}"#);
                let member = match target {
                    AbsentSetting::ValuePresentation => {
                        format!(r#""valuePresentation":{{"version":1,"renderers":{{{entry}}}}}"#)
                    }
                    AbsentSetting::TimestampEntry => entry,
                };
                let prefix = if comma { "," } else { "" };
                result.insert_str(position, &format!("{prefix}{member}"));
            }
        }
        result
    }
}

fn require_empty(
    presentation: &Members<'_>,
    key: &str,
    open: char,
    close: char,
) -> Result<(), TimeDisplayRefusal> {
    if let Some(value) = presentation.get(key)? {
        let contents = value
            .get()
            .strip_prefix(open)
            .and_then(|v| v.strip_suffix(close))
            .ok_or(TimeDisplayRefusal::Malformed)?;
        if !contents.trim().is_empty() {
            // Rules/overrides can take precedence over the exact slice we
            // support, including custom overrides that bypass the global gate.
            return Err(TimeDisplayRefusal::Unsupported);
        }
    }
    Ok(())
}

fn validate_options(text: &str) -> Result<(), TimeDisplayRefusal> {
    let options = Members::parse(text)?;
    let interpretation = Members::parse(required(&options, "interpretation")?)?;
    let display_zone = Members::parse(required(&options, "displayTimeZone")?)?;
    let kind: String = scalar(required(&interpretation, "kind")?)?;
    let zone: String = scalar(required(&display_zone, "kind")?)?;
    let format: String = scalar(required(&options, "format")?)?;
    if options.0.len() != 3
        || interpretation.0.len() != 1
        || display_zone.0.len() != 1
        || kind != "native"
        || format != "iso"
        || !matches!(zone.as_str(), "utc" | "local")
    {
        return Err(TimeDisplayRefusal::Unsupported);
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[path = "time_display_tests.rs"]
mod tests;
