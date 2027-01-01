use super::*;

#[test]
fn base64_uses_standard_padding() {
    assert_eq!(bytes_to_base64(b""), "");
    assert_eq!(bytes_to_base64(b"f"), "Zg==");
    assert_eq!(bytes_to_base64(b"fo"), "Zm8=");
    assert_eq!(bytes_to_base64(b"foo"), "Zm9v");
    assert_eq!(crate::bytes_to_base64(b"foo"), "Zm9v");
    assert_eq!(bytes_to_base64(&[0, 1, 2, 3]), "AAECAw==");
}

#[test]
fn encodes_the_rfc_4648_test_vectors() {
    let cases: [(&[u8], &str); 7] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
    ];
    for (bytes, expected) in cases {
        assert_eq!(bytes_to_base64(bytes), expected, "input {bytes:?}");
    }
}

#[test]
fn encodes_binary_bytes_not_text() {
    // Every byte value, including NUL and 0xFF, must survive exactly as
    // `String.fromCharCode(...bytes)` + `btoa` would carry it.
    let all: Vec<u8> = (0..=255u8).collect();
    let encoded = bytes_to_base64(&all);
    assert_eq!(base64_to_bytes(&encoded).unwrap(), all);
    assert_eq!(bytes_to_base64(&[0, 0, 0]), "AAAA");
    assert_eq!(bytes_to_base64(&[255, 255, 255]), "////");
}

#[test]
fn decodes_the_rfc_4648_test_vectors() {
    let cases: [(&str, &[u8]); 7] = [
        ("", b""),
        ("Zg==", b"f"),
        ("Zm8=", b"fo"),
        ("Zm9v", b"foo"),
        ("Zm9vYg==", b"foob"),
        ("Zm9vYmE=", b"fooba"),
        ("Zm9vYmFy", b"foobar"),
    ];
    for (encoded, expected) in cases {
        assert_eq!(
            base64_to_bytes(encoded).unwrap(),
            expected,
            "input {encoded:?}"
        );
    }
}

#[test]
fn round_trips_every_length() {
    for len in 0..40usize {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
        let encoded = bytes_to_base64(&bytes);
        assert_eq!(base64_to_bytes(&encoded).unwrap(), bytes, "len {len}");
    }
}

#[test]
fn round_trips_utf8_payload_bytes() {
    // The wire carries bytes, not text: a UTF-8 string encoded to bytes
    // must come back byte-identical and still decode as the same text.
    let text = "你好, DataZen 🚀";
    let bytes = text.as_bytes();
    let decoded = base64_to_bytes(&bytes_to_base64(bytes)).unwrap();
    assert_eq!(decoded, bytes);
    assert_eq!(std::str::from_utf8(&decoded).unwrap(), text);
}

#[test]
fn decodes_without_padding() {
    // `atob` accepts the 2/3-char final quantum with no `=` at all.
    assert_eq!(base64_to_bytes("Zg").unwrap(), b"f");
    assert_eq!(base64_to_bytes("Zm8").unwrap(), b"fo");
}

#[test]
fn strips_ascii_whitespace_like_atob() {
    assert_eq!(base64_to_bytes(" Zm9 v\n").unwrap(), b"foo");
    assert_eq!(base64_to_bytes("Zm9v\r\t ").unwrap(), b"foo");
}

#[test]
fn forgives_unused_trailing_bits() {
    // 'Y','R' -> 0b011000 010001 -> first byte 0b01100001 = 'a'; the
    // leftover low bits are ignored, exactly as forgiving decode does.
    assert_eq!(base64_to_bytes("YR==").unwrap(), b"a");
    assert_eq!(base64_to_bytes("YQ==").unwrap(), b"a");
}

#[test]
fn rejects_bad_lengths() {
    assert_eq!(base64_to_bytes("A"), Err(Base64DecodeError::InvalidLength));
    assert_eq!(
        base64_to_bytes("Zm9v="),
        Err(Base64DecodeError::InvalidLength)
    );
    assert_eq!(
        base64_to_bytes("ABCDE"),
        Err(Base64DecodeError::InvalidLength)
    );
}

#[test]
fn rejects_invalid_and_non_ascii_characters() {
    assert_eq!(
        base64_to_bytes("Zm9!").unwrap_err(),
        Base64DecodeError::InvalidCharacter
    );
    assert_eq!(
        base64_to_bytes("Z=9v").unwrap_err(),
        Base64DecodeError::InvalidCharacter
    );
    // A non-ASCII code point in the base64 text is never a valid sextet.
    assert_eq!(
        base64_to_bytes("Zm9vé").unwrap_err(),
        Base64DecodeError::InvalidCharacter
    );
    // A pad on a non-multiple-of-four tail is a stray `=`, not padding.
    assert_eq!(
        base64_to_bytes("Zg=").unwrap_err(),
        Base64DecodeError::InvalidCharacter
    );
}

#[test]
fn error_display_is_informational_without_payload() {
    assert_eq!(
        Base64DecodeError::InvalidLength.to_string(),
        "invalid base64 length"
    );
    assert_eq!(
        Base64DecodeError::InvalidCharacter.to_string(),
        "invalid base64 character"
    );
}
