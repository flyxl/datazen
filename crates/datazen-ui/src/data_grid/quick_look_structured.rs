//! R39 structured Quick Look extension. No entry or state registration.
//! Only an already-attested driver String may be classified by this module.
#![allow(dead_code)]

use crate::{
    components::data_table::detail_panel::OwnedValue,
    ui::json_viewer::{JsonDisplayMode, JsonViewer},
};
use rune::El;
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{collections::BTreeSet, rc::Rc};

const QUICK_LOOK_MAX_BYTES: usize = 16 * 1024;

struct JsonBudget<'a> {
    remaining: &'a mut usize,
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for JsonBudget<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        if self.depth > 12 || *self.remaining == 0 {
            return Err(de::Error::custom("JSON inspection bound exceeded"));
        }
        *self.remaining -= 1;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for JsonBudget<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bounded JSON")
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E: de::Error>(self, _v: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _v: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _v: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, _v: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: de::Error>(self, _v: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq
            .next_element_seed(JsonBudget {
                depth: self.depth + 1,
                remaining: &mut *self.remaining,
            })?
            .is_some()
        {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if key.len() > 256 || !keys.insert(key) {
                return Err(de::Error::custom("JSON key exceeds bound or is duplicated"));
            }
            map.next_value_seed(JsonBudget {
                depth: self.depth + 1,
                remaining: &mut *self.remaining,
            })?;
        }
        Ok(())
    }
}

fn looks_structured(value: &str) -> bool {
    matches!(value.trim_start().as_bytes().first(), Some(b'{' | b'['))
}

pub(super) fn admits_structure(value: &str) -> bool {
    if value.len() > QUICK_LOOK_MAX_BYTES || !looks_structured(value) {
        return false;
    }
    let mut parser = serde_json::Deserializer::from_str(value);
    let mut remaining = 256;
    JsonBudget {
        remaining: &mut remaining,
        depth: 0,
    }
    .deserialize(&mut parser)
    .is_ok()
        && parser.end().is_ok()
}

pub(super) struct Structured {
    raw: String,
    parsed: Rc<Value>,
    mode: JsonDisplayMode,
    toggled: BTreeSet<String>,
}

pub(super) enum Intent {
    Mode(JsonDisplayMode),
    Toggle(String),
}

impl Structured {
    pub(super) fn from_delivery(ty: &str, value: OwnedValue<'_>) -> Option<Self> {
        let OwnedValue::Text(raw) = value else {
            return None;
        };
        if !["TEXT", "VARCHAR", "CLOB"]
            .iter()
            .any(|t| ty.eq_ignore_ascii_case(t))
            || !admits_structure(raw)
        {
            return None;
        }
        let parsed: Value = serde_json::from_str(raw).ok()?;
        if !parsed.is_object() && !parsed.is_array() {
            return None;
        }
        Some(Self {
            raw: raw.into(),
            parsed: Rc::new(parsed),
            mode: JsonDisplayMode::Tree,
            toggled: BTreeSet::new(),
        })
    }

    pub(super) fn matches_delivery(&self, v: OwnedValue<'_>) -> bool {
        matches!(v, OwnedValue::Text(raw) if raw == self.raw.as_str())
    }

    /// Invoke only after the live Detail owner and exact modal ticket were
    /// revalidated. No renderer callback acts on a stored path by itself.
    pub(super) fn apply(&mut self, intent: Intent) -> bool {
        match intent {
            Intent::Mode(mode) if mode != self.mode => {
                self.mode = mode;
                true
            }
            Intent::Toggle(path)
                if self.mode == JsonDisplayMode::Tree
                    && is_branch_by_rendered_path(&self.parsed, "root", &path) =>
            {
                if !self.toggled.remove(&path) {
                    self.toggled.insert(path);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn render<S: 'static>(
        &self,
        dark: bool,
        key: &str,
        send: impl Fn(&mut S, Intent) + Clone + 'static,
    ) -> El {
        let send_mode = send.clone();
        JsonViewer::new(key, &self.raw)
            .restricted_read_only(Rc::clone(&self.parsed))
            .mode(self.mode)
            .toggled(&self.toggled)
            .on_mode(move |state: &mut S, mode| send_mode(state, Intent::Mode(mode)))
            .on_toggle(move |state: &mut S, path| send(state, Intent::Toggle(path)))
            .build(dark)
    }
}

// Same visible path construction as JsonViewer; ambiguous paths do not get
// a permissive toggle. This lookup is bounded by validated node count/depth.
fn is_branch_by_rendered_path(value: &Value, here: &str, wanted: &str) -> bool {
    fn count(v: &Value, here: &str, wanted: &str) -> (usize, bool) {
        let mut bounds = (
            usize::from(here == wanted),
            here == wanted && (v.is_array() || v.is_object()),
        );
        let mut update = |(n, branch)| {
            bounds.0 += n;
            bounds.1 |= branch;
        };
        match v {
            Value::Object(map) => {
                for (key, val) in map {
                    let component: String = key
                        .as_bytes()
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect();
                    update(count(val, &format!("{here}.~{component}"), wanted));
                }
            }
            Value::Array(from) => {
                for (i, val) in from.iter().enumerate() {
                    update(count(val, &format!("{here}[{i}]"), wanted));
                }
            }
            _ => {}
        }
        bounds
    }
    count(value, here, wanted) == (1, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_real_typed_structured_text_and_preserves_raw() {
        let raw = " \n { \"z\": [\"界\"], \"a\": {\"k\":true} }  ";
        let mut v = Structured::from_delivery("TEXT", OwnedValue::Text(raw)).unwrap();
        assert_eq!(v.raw, raw);
        assert!(!v.matches_delivery(OwnedValue::Text(raw.trim())));
        assert!(v.matches_delivery(OwnedValue::Text(raw)));
        assert!(v.apply(Intent::Toggle("root.~61".into())));
        assert!(!v.apply(Intent::Toggle("root.~61.~6b".into())));
        assert!(!v.apply(Intent::Toggle("root.unknown".into())));
        assert!(v.apply(Intent::Mode(JsonDisplayMode::Raw)));
        assert!(!v.apply(Intent::Toggle("root.~61".into())));
        assert!(v.apply(Intent::Mode(JsonDisplayMode::Minify)));
        assert!(Structured::from_delivery("BLOB", OwnedValue::Text(raw)).is_none());
        assert!(Structured::from_delivery("TEXT", OwnedValue::Null).is_none());
        assert!(Structured::from_delivery("TEXT", OwnedValue::Text("{}")).is_some());
        for deny in [r#"{"a":1,"\u0061":2}"#, "3", "[] tail"] {
            assert!(
                Structured::from_delivery("TEXT", OwnedValue::Text(deny)).is_none(),
                "{deny}"
            );
        }
    }
}
