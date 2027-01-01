use super::KvStringHex;

#[test]
fn preserves_binary_and_empty_values_and_bounds_the_prefix() {
    let bytes: Vec<u8> = (0..=255).chain([0xff, 0]).collect();
    let hex = KvStringHex::from_bytes(&bytes);
    assert_eq!(hex.bytes, bytes[..256]);
    assert_eq!(hex.byte_len, 258);
    let empty = KvStringHex::from_bytes(&[]);
    assert!(empty.bytes.is_empty());
    assert_eq!(empty.byte_len, 0);
}
