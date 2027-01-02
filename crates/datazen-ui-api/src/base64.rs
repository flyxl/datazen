
use std::error::Error;
use std::fmt;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn bytes_to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index] as u32;
        let second = if index + 1 < bytes.len() {
            bytes[index + 1] as u32
        } else {
            0
        };
        let third = if index + 2 < bytes.len() {
            bytes[index + 2] as u32
        } else {
            0
        };
        let packed = (first << 16) | (second << 8) | third;
        out.push(BASE64_ALPHABET[((packed >> 18) & 63) as usize] as char);
        out.push(BASE64_ALPHABET[((packed >> 12) & 63) as usize] as char);
        out.push(if index + 1 < bytes.len() {
            BASE64_ALPHABET[((packed >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if index + 2 < bytes.len() {
            BASE64_ALPHABET[(packed & 63) as usize] as char
        } else {
            '='
        });
        index += 3;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base64DecodeError {
    InvalidLength,
    InvalidCharacter,
}

impl fmt::Display for Base64DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => f.write_str("invalid base64 length"),
            Self::InvalidCharacter => f.write_str("invalid base64 character"),
        }
    }
}

impl Error for Base64DecodeError {}

fn is_ascii_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}' | '\u{000A}' | '\u{000C}' | '\u{000D}' | '\u{0020}'
    )
}

fn sextet(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn base64_to_bytes(data: &str) -> Result<Vec<u8>, Base64DecodeError> {
    let mut cleaned = Vec::with_capacity(data.len());
    for ch in data.chars() {
        if is_ascii_whitespace(ch) {
            continue;
        }
        if !ch.is_ascii() {
            return Err(Base64DecodeError::InvalidCharacter);
        }
        cleaned.push(ch as u8);
    }

    if cleaned.len() % 4 == 0 {
        while cleaned.last() == Some(&b'=') {
            cleaned.pop();
        }
    }

    if cleaned.len() % 4 == 1 {
        return Err(Base64DecodeError::InvalidLength);
    }

    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    let mut i = 0;
    while i < cleaned.len() {
        let take = (cleaned.len() - i).min(4);
        if take < 2 {
            return Err(Base64DecodeError::InvalidLength);
        }
        let mut s = [0u8; 4];
        for (slot, byte) in s[..take].iter_mut().zip(&cleaned[i..i + take]) {
            *slot = sextet(*byte).ok_or(Base64DecodeError::InvalidCharacter)?;
        }
        out.push((s[0] << 2) | (s[1] >> 4));
        if take >= 3 {
            out.push(((s[1] & 0x0F) << 4) | (s[2] >> 2));
        }
        if take == 4 {
            out.push(((s[2] & 0x03) << 6) | s[3]);
        }
        i += 4;
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
