//! All renderer RGB channels are linear. Alpha is always unmodified.
use rune::{color::srgb_decode, Color};

pub(crate) fn srgb([r, g, b]: [f32; 3], a: f32) -> Color {
    Color {
        r: srgb_decode(r),
        g: srgb_decode(g),
        b: srgb_decode(b),
        a,
    }
}

pub(crate) fn srgb8(bytes: [u8; 3], alpha: f32) -> Color {
    srgb(bytes.map(|v| f32::from(v) / 255.0), alpha)
}

pub(crate) fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    srgb8([r, g, b], 1.0)
}

/// Rune's short-hex decoder indexes individual bytes.
pub(crate) fn hex(value: &str) -> Option<Color> {
    if !value.is_ascii() {
        return None;
    }
    rune::color::hex(value)
}
