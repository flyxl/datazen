
use std::sync::atomic::{AtomicU64, Ordering};

const ID_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const SUFFIX_SPACE: u64 = 36 * 36 * 36 * 36 * 36 * 36;
const SUFFIX_LEN: usize = 6;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn suffix(value: u64) -> String {
    let mut value = value % SUFFIX_SPACE;
    let mut chars = ['0'; SUFFIX_LEN];
    for slot in chars.iter_mut().rev() {
        *slot = ID_ALPHABET[(value % 36) as usize] as char;
        value /= 36;
    }
    chars.into_iter().collect()
}

fn next_suffix() -> String {
    suffix(NEXT_ID.fetch_add(1, Ordering::Relaxed))
}

pub fn new_column_id() -> String {
    format!("col_{}", next_suffix())
}

pub fn new_index_id() -> String {
    format!("idx_{}", next_suffix())
}
