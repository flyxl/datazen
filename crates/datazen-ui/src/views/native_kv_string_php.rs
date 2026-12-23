//! Read-only PHP primitives/arrays JSON preview. No object or reference resolution.
use serde_json::{Map, Number, Value};
use std::collections::BTreeSet;

const MAX_INPUT: usize = 256;
const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 128;

const INVALID: &str = "Invalid or truncated PHP serialized data.";
const UNSUPPORTED: &str = "Only PHP serialized primitives and arrays are supported.";
const LIMIT: &str = "PHP preview exceeds the array depth or node limit.";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Integer(i64),
    String(&'a str),
}

struct Parser<'a> {
    rest: &'a [u8],
    nodes: usize,
}

pub(super) fn preview(stored: &[u8]) -> Result<String, &'static str> {
    let value = parse(stored)?;
    super::msgpack::pretty_bounded(
        &value,
        "PHP JSON exceeds the 4096-byte preview limit.",
        INVALID,
    )
}

fn parse(stored: &[u8]) -> Result<Value, &'static str> {
    if stored.len() > MAX_INPUT {
        return Err("PHP preview requires at most 256 complete stored bytes.");
    }
    let mut parser = Parser {
        rest: stored,
        nodes: MAX_NODES,
    };
    let value = parser.value(0)?;
    if !parser.rest.is_empty() {
        return Err("PHP preview requires one value without trailing bytes.");
    }
    Ok(value)
}

fn canonical_int(raw: &[u8]) -> Result<i64, &'static str> {
    let text = std::str::from_utf8(raw).map_err(|_| INVALID)?;
    let number = text.parse::<i64>().map_err(|_| INVALID)?;
    if number.to_string() != text {
        return Err(INVALID);
    }
    Ok(number)
}

impl<'a> Parser<'a> {
    fn charge(&mut self) -> Result<(), &'static str> {
        self.nodes = self.nodes.checked_sub(1).ok_or(LIMIT)?;
        Ok(())
    }

    fn byte(&mut self) -> Result<u8, &'static str> {
        let (&byte, rest) = self.rest.split_first().ok_or(INVALID)?;
        self.rest = rest;
        Ok(byte)
    }

    fn expect(&mut self, expected: u8) -> Result<(), &'static str> {
        if self.byte()? != expected {
            return Err(INVALID);
        }
        Ok(())
    }

    fn until(&mut self, delimiter: u8) -> Result<&'a [u8], &'static str> {
        let end = self
            .rest
            .iter()
            .position(|&b| b == delimiter)
            .ok_or(INVALID)?;
        let (token, tail) = self.rest.split_at(end);
        self.rest = &tail[1..];
        Ok(token)
    }

    fn size(&mut self) -> Result<usize, &'static str> {
        let raw = self.until(b':')?;
        if raw.is_empty()
            || (raw.len() > 1 && raw[0] == b'0')
            || !raw.iter().all(u8::is_ascii_digit)
        {
            return Err(INVALID);
        }
        raw.iter().try_fold(0usize, |value, byte| {
            value
                .checked_mul(10)
                .and_then(|x| x.checked_add(usize::from(*byte - b'0')))
                .ok_or(INVALID)
        })
    }

    fn string(&mut self) -> Result<&'a str, &'static str> {
        self.expect(b':')?;
        let len = self.size()?;
        self.expect(b'"')?;
        let bytes = self.rest.get(..len).ok_or(INVALID)?;
        self.rest = &self.rest[len..];
        self.expect(b'"')?;
        self.expect(b';')?;
        std::str::from_utf8(bytes).map_err(|_| "PHP string content is not valid UTF-8.")
    }

    fn integer(&mut self) -> Result<i64, &'static str> {
        self.expect(b':')?;
        canonical_int(self.until(b';')?)
    }

    fn number(&mut self) -> Result<Number, &'static str> {
        self.expect(b':')?;
        let raw = self.until(b';')?;
        // JSON's decimal grammar is a deliberately strict finite subset of
        // PHP double literals. Reject whitespace, overflow and special values.
        if raw.is_empty()
            || !raw
                .iter()
                .all(|b| b.is_ascii_digit() || b"-+.eE".contains(b))
        {
            return Err(INVALID);
        }
        let decimal: Number = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        decimal.as_f64().and_then(Number::from_f64).ok_or(INVALID)
    }

    fn value(&mut self, depth: usize) -> Result<Value, &'static str> {
        self.charge()?;
        Ok(match self.byte()? {
            b'N' => {
                self.expect(b';')?;
                Value::Null
            }
            b'b' => {
                self.expect(b':')?;
                match self.until(b';')? {
                    b"0" => Value::Bool(false),
                    b"1" => Value::Bool(true),
                    _ => return Err(INVALID),
                }
            }
            b'i' => Value::Number(Number::from(self.integer()?)),
            b'd' => Value::Number(self.number()?),
            b's' => Value::String(self.string()?.to_owned()),
            b'a' if depth < MAX_DEPTH => return self.array(depth),
            b'a' => return Err(LIMIT),
            _ => return Err(UNSUPPORTED),
        })
    }

    fn key(&mut self) -> Result<Key<'a>, &'static str> {
        self.charge()?;
        match self.byte()? {
            b'i' => self.integer().map(Key::Integer),
            b's' => {
                let key = self.string()?;
                if canonical_int(key.as_bytes()).is_ok() {
                    return Err(
                        "PHP preview refuses numeric strings that could alias integer keys.",
                    );
                }
                Ok(Key::String(key))
            }
            _ => Err("PHP preview supports only integer or UTF-8 string array keys."),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, &'static str> {
        self.expect(b':')?;
        let count = self.size()?;
        self.expect(b'{')?;
        // Each pair consumes at least two nodes and at least six bytes
        // (e.g. i:0;N;). Never reserve or walk a declared impossible count.
        if count > self.nodes / 2 {
            return Err(LIMIT);
        }
        if count > self.rest.len() / 6 {
            return Err(INVALID);
        }

        let mut unique = BTreeSet::new();
        let mut pairs = Vec::new();
        let mut integer_kind = None;
        let mut is_list = true;
        for index in 0..count {
            let key = self.key()?;
            let integer = matches!(key, Key::Integer(_));
            if integer_kind.is_some_and(|kind| kind != integer) {
                return Err("PHP preview refuses arrays with mixed integer and string keys.");
            }
            integer_kind = Some(integer);
            is_list &= matches!(&key, Key::Integer(key) if *key == index as i64);
            if !unique.insert(key) {
                return Err("PHP preview refuses duplicate array keys.");
            }
            pairs.push((key, self.value(depth + 1)?));
        }
        self.expect(b'}')?;
        if is_list {
            return Ok(Value::Array(
                pairs.into_iter().map(|(_, value)| value).collect(),
            ));
        }
        Ok(Value::Object(
            pairs
                .into_iter()
                .map(|(key, value)| {
                    let key = match key {
                        Key::Integer(number) => number.to_string(),
                        Key::String(string) => string.to_owned(),
                    };
                    (key, value)
                })
                .collect::<Map<_, _>>(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strict_scalars_lists_and_unicode_byte_length() {
        assert_eq!(parse(br#"s:3:"x"y";"#), Ok(json!("x\"y")));
        assert_eq!(parse(b"N;"), Ok(Value::Null));
        assert_eq!(parse(b"b:0;"), Ok(json!(false)));
        assert_eq!(parse(b"i:-9223372036854775808;"), Ok(json!(i64::MIN)));
        let sample = r#"a:2:{s:3:"雪";a:2:{i:0;N;i:1;b:1;}s:1:"n";d:-1.25E+2;}"#;
        assert_eq!(
            parse(sample.as_bytes()),
            Ok(json!({"雪":[null,true],"n":-125.0}))
        );
        assert_eq!(parse(b"a:0:{}"), Ok(json!([])));
        assert_eq!(
            parse(b"a:2:{i:4;i:1;i:-1;N;}"),
            Ok(json!({"4":1,"-1":null}))
        );
    }

    #[test]
    fn guarded_tags_counts_numbers_and_key_types() {
        for bad in [
            b"O:8:\"stdClass\":0:{}".as_slice(),
            b"C:1:\"X\":0:{}",
            b"r:1;",
            b"R:1;",
            b"b:10;",
            b"b:2;",
            b"i:+1;",
            b"i:01;",
            b"i:-0;",
            b"i:9223372036854775808;",
            b"d:INF;",
            b"d:NAN;",
            b"d:1e999;",
            b"d: 1;",
            b"N;N;",
            b"s:1:\"\xff\";",
            "s:1:\"雪\";".as_bytes(),
            b"s:9000:\"a\";",
            b"a:01:{i:0;N;}",
            b"a:2:{i:0;N;}",
            b"a:9999999999999999999999:{}",
            br#"a:2:{i:0;N;s:1:"x";N;}"#,
            br#"a:1:{s:1:"0";N;}"#,
            br#"a:2:{s:1:"a";N;s:1:"a";N;}"#,
            b"a:2:{i:0;N;i:0;N;}",
            b"a:1:{b:1;N;}",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn preview_routes_to_the_shared_bounded_writer() {
        assert_eq!(
            preview(br#"a:1:{s:1:"a";i:1;}"#),
            Ok("{\n  \"a\": 1\n}".into())
        );
        assert_eq!(
            super::super::msgpack::pretty_bounded(
                &json!("x".repeat(4095)),
                "PHP JSON exceeds the 4096-byte preview limit.",
                INVALID,
            ),
            Err("PHP JSON exceeds the 4096-byte preview limit.")
        );
    }

    #[test]
    fn malformed_declared_nodes_and_actual_depth_are_bounded() {
        assert!(parse(&[b'N'; MAX_INPUT + 1]).is_err());
        assert_eq!(parse(b"a:64:{}"), Err(LIMIT));
        let nested = |depth| format!("{}N;{}", "a:1:{i:0;".repeat(depth), "}".repeat(depth));
        assert!(parse(nested(MAX_DEPTH).as_bytes()).is_ok());
        assert_eq!(parse(nested(MAX_DEPTH + 1).as_bytes()), Err(LIMIT));
    }
}
