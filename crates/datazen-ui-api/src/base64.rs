//! Base64 conversion for the wire's byte payloads — ported from React
//! `packages/frontend/src/lib/base64.ts` (task T310, seg2 lib layer).
//!
//! The native file dialogs exchange binary as base64 because the value has to
//! cross the IPC boundary as JSON text; the grid's own byte payloads travel as
//! untagged number arrays. React keeps exactly two helpers here so the padding
//! rules cannot drift between callers.
//!
//! - [`crate::bytes_to_base64`] is `bytesToBase64`: standard padded RFC 4648 base64,
//!   the byte-for-byte equivalent of `btoa(String.fromCharCode(...bytes))`.
//! - [`base64_to_bytes`] is `base64ToBytes`: the byte-for-byte equivalent of
//!   `atob(data)` followed by a `Uint8Array` copy.
//!
//! ## No new dependency
//!
//! `atob`/`btoa` follow the WHATWG *forgiving-base64* algorithm, whose exact
//! leniency (ASCII-whitespace stripping, trailing-`=` handling, no trailing-bit
//! validation) is not the default of any single `base64` crate configuration.
//! The decoder pins those rules without adding a
//! dependency to this crate, and lets every edge case be tested in-file.
//!
//! ## Divergence from the JavaScript original
//!
//! - JS `atob` throws `InvalidCharacterError`; Rust returns
//!   [`Base64DecodeError`] instead — no panic on a production path.
//! - JS strings are UTF-16; this module operates on bytes (the wire payload).
//!   A non-ASCII character in the *base64 text* is rejected, exactly as `atob`
//!   rejects any code unit outside the base64 alphabet. UTF-8 bytes carried
//!   *inside* a valid payload round-trip untouched (see the tests).

use std::error::Error;
use std::fmt;

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encode bytes for the file dialog and import/export payloads.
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

/// Why a base64 string could not be decoded, mirroring `atob`'s
/// `InvalidCharacterError` split into its two causes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base64DecodeError {
    /// The length after whitespace/padding cleanup is `1 mod 4` — `atob`'s
    /// "string should be (a multiple of 4)-length or 2/3 trailing bits" case.
    InvalidLength,
    /// A byte outside the base64 alphabet (and not a legal trailing `=`),
    /// including any non-ASCII character in the input.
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

/// The five code points the WHATWG algorithm calls "ASCII whitespace".
fn is_ascii_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}' | '\u{000A}' | '\u{000C}' | '\u{000D}' | '\u{0020}'
    )
}

/// One base64 character's sextet, or `None` for anything outside the alphabet.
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

/// `atob(data)` + the `Uint8Array` copy, as a `Result`: the forgiving-base64
/// decode algorithm from the WHATWG spec, minus the throw.
///
/// In particular it strips ASCII whitespace, removes trailing `=` only when
/// the cleaned length is a multiple of four, rejects a `1 mod 4` length, and
/// does **not** validate the unused trailing bits of the last quantum — the
/// leniency that distinguishes `atob` from a strict decoder.
pub fn base64_to_bytes(data: &str) -> Result<Vec<u8>, Base64DecodeError> {
    // 1. Drop ASCII whitespace; any remaining non-ASCII code point is invalid.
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

    // 2. Trailing padding is only understood on a multiple-of-four length;
    //    a lone `=` on a 2/3-length tail stays put and is then an invalid char.
    if cleaned.len() % 4 == 0 {
        while cleaned.last() == Some(&b'=') {
            cleaned.pop();
        }
    }

    // 3. A `1 mod 4` length can never encode anything.
    if cleaned.len() % 4 == 1 {
        return Err(Base64DecodeError::InvalidLength);
    }

    // 4. Decode quanta of four sextets; the final quantum may hold 2 or 3.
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
