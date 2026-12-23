//! Strict, parse-only MessagePack to a bounded, read-only JSON preview.
use rmpv::{decode::read_value_ref_with_max_depth, ValueRef};
use serde_json::{Map, Number, Value};
use std::io::{self, Write};

const MAX_INPUT: usize = 256;
const MAX_OUTPUT: usize = 4096;
// The borrowed reader spends multiple recursion steps for some scalars.
const PARSER_DEPTH: usize = 64;
const MAX_CONTAINER_DEPTH: usize = 16;
const MAX_NODES: usize = 256;

const INVALID: &str = "Invalid, truncated, or too deeply nested MessagePack.";
const UNSUPPORTED: &str = "This MessagePack value cannot be represented by the JSON preview.";
const OVERFLOW: &str = "MessagePack JSON exceeds the 4096-byte preview limit.";

pub(super) fn preview(stored: &[u8]) -> Result<String, &'static str> {
    if stored.len() > MAX_INPUT {
        return Err("MessagePack preview requires at most 256 complete stored bytes.");
    }
    let mut remaining = stored;
    let value = read_value_ref_with_max_depth(&mut remaining, PARSER_DEPTH).map_err(|_| INVALID)?;
    if !remaining.is_empty() {
        return Err("MessagePack preview requires exactly one value without trailing bytes.");
    }
    let mut nodes = MAX_NODES;
    let value = to_json(value, 0, &mut nodes)?;
    pretty_bounded(&value, OVERFLOW, UNSUPPORTED)
}

fn charge(nodes: &mut usize) -> Result<(), &'static str> {
    *nodes = nodes.checked_sub(1).ok_or(INVALID)?;
    Ok(())
}

fn to_json(value: ValueRef<'_>, depth: usize, nodes: &mut usize) -> Result<Value, &'static str> {
    charge(nodes)?;
    let number = |value: f64| {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or(UNSUPPORTED)
    };
    Ok(match value {
        ValueRef::Nil => Value::Null,
        ValueRef::Boolean(value) => Value::Bool(value),
        ValueRef::Integer(value) => Value::Number(match value.as_i64() {
            Some(value) => Number::from(value),
            None => Number::from(value.as_u64().ok_or(UNSUPPORTED)?),
        }),
        ValueRef::F32(value) => return number(f64::from(value)),
        ValueRef::F64(value) => return number(value),
        ValueRef::String(value) => Value::String(value.as_str().ok_or(UNSUPPORTED)?.to_owned()),
        ValueRef::Array(values) if depth < MAX_CONTAINER_DEPTH => Value::Array(
            values
                .into_iter()
                .map(|value| to_json(value, depth + 1, nodes))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        ValueRef::Map(entries) if depth < MAX_CONTAINER_DEPTH => {
            let mut object = Map::new();
            for (key, value) in entries {
                charge(nodes)?;
                let ValueRef::String(key) = key else {
                    return Err(UNSUPPORTED);
                };
                let key = key.as_str().ok_or(UNSUPPORTED)?;
                if object.contains_key(key) {
                    return Err("MessagePack has a duplicate JSON object key.");
                }
                object.insert(key.to_owned(), to_json(value, depth + 1, nodes)?);
            }
            Value::Object(object)
        }
        ValueRef::Array(_) | ValueRef::Map(_) => return Err(INVALID),
        // No lossy binary-to-text, extension resolution, or object reconstruction.
        ValueRef::Binary(_) | ValueRef::Ext(_, _) => return Err(UNSUPPORTED),
    })
}

struct BoundedJson {
    bytes: Vec<u8>,
    overflow: bool,
}

impl Write for BoundedJson {
    fn write(&mut self, incoming: &[u8]) -> io::Result<usize> {
        if incoming.len() > MAX_OUTPUT - self.bytes.len() {
            self.overflow = true;
            return Err(io::Error::other("Structured JSON preview output cap."));
        }
        self.bytes.extend_from_slice(incoming);
        Ok(incoming.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn pretty_bounded(
    value: &Value,
    overflow: &'static str,
    invalid: &'static str,
) -> Result<String, &'static str> {
    let mut out = BoundedJson {
        bytes: Vec::with_capacity(MAX_OUTPUT),
        overflow: false,
    };
    if serde_json::to_writer_pretty(&mut out, value).is_err() {
        return Err(if out.overflow { overflow } else { invalid });
    }
    String::from_utf8(out.bytes).map_err(|_| invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmpv::{encode::write_value, Value as Mp};

    fn encoded(value: Mp) -> Vec<u8> {
        let mut wire = Vec::new();
        write_value(&mut wire, &value).unwrap();
        wire
    }

    #[test]
    fn strict_tiny_messagepack_unicode_map() {
        let wire = encoded(Mp::Map(vec![
            (
                Mp::from("雪"),
                Mp::Array(vec![Mp::from(1), Mp::Boolean(true), Mp::Nil]),
            ),
            (Mp::from("z"), Mp::from(u64::MAX)),
        ]));
        let json = serde_json::from_str::<Value>(&preview(&wire).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"雪": [1, true, null], "z": u64::MAX})
        );
        assert_eq!(preview(&encoded(Mp::Nil)), Ok("null".into()));
    }

    #[test]
    fn refused_invalid_lossy_ambiguous_and_unsupported_values() {
        for wire in [
            vec![0x91],                         // missing sole array member
            vec![0xc0, 0x00],                   // a second value, not padding
            vec![0xa1, 0xff],                   // invalid UTF-8
            vec![0x81, 0xa1, 0xff, 0xc0],       // invalid UTF-8 map key
            vec![0xdb, 0xff, 0xff, 0xff, 0xff], // impossible string length
            vec![0xdd, 0xff, 0xff, 0xff, 0xff], // impossible array length
            encoded(Mp::Map(vec![(Mp::from(1), Mp::Nil)])),
            encoded(Mp::Map(vec![
                (Mp::from("x"), Mp::Nil),
                (Mp::from("x"), Mp::Nil),
            ])),
            encoded(Mp::Binary(vec![0])),
            encoded(Mp::Ext(3, vec![0])),
            encoded(Mp::F64(f64::INFINITY)),
        ] {
            assert!(preview(&wire).is_err(), "{wire:?}");
        }
    }

    #[test]
    fn pre_parse_input_post_parse_depth_and_write_limits() {
        assert!(preview(&[0; MAX_INPUT + 1]).is_err());
        let mut deep = vec![0x91; MAX_CONTAINER_DEPTH + 1];
        deep.push(0xc0);
        assert!(preview(&deep).is_err());

        // Small stored input, bounded depth, but pretty indentation alone
        // makes the projected JSON exceed 4096 bytes.
        let mut expanded = encoded(Mp::Array(vec![Mp::Nil; 160]));
        for _ in 0..MAX_CONTAINER_DEPTH - 1 {
            expanded.insert(0, 0x91);
        }
        assert!(expanded.len() <= MAX_INPUT);
        assert_eq!(preview(&expanded), Err(OVERFLOW));
        assert_eq!(
            pretty_bounded(
                &Value::String("a".repeat(MAX_OUTPUT - 2)),
                OVERFLOW,
                UNSUPPORTED
            )
            .unwrap()
            .len(),
            MAX_OUTPUT
        );
        assert_eq!(
            pretty_bounded(
                &Value::String("a".repeat(MAX_OUTPUT - 1)),
                OVERFLOW,
                UNSUPPORTED
            ),
            Err(OVERFLOW)
        );
    }
}
