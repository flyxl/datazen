//! Quick Look for exact binary bytes, with bounded hex and image previews.

use crate::{
    i18n::t,
    ui::{
        badge::{Badge, BadgeTone},
        kit::kit,
    },
};
use rune::{col, el, row, text, El, Image, ImageCache, ScrollSpec, SurfaceFit};
use std::{
    fmt::Write,
    sync::{Arc, OnceLock},
};

const ROW: usize = 16;
const HEX_VIEWPORT_MAX: f32 = 360.0;
const ROW_HEIGHT: f32 = 20.0;
const HEX_PAD: f32 = 8.0;

pub(super) struct PreviewImage {
    pub(super) image: Image,
    mime: &'static str,
    pub(super) extension: &'static str,
}

fn image_kind(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Some(("image/png", "png")),
        [0xff, 0xd8, 0xff, ..] => Some(("image/jpeg", "jpg")),
        [b'G', b'I', b'F', b'8', ..] => Some(("image/gif", "gif")),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => {
            Some(("image/webp", "webp"))
        }
        [b'B', b'M', ..] => Some(("image/bmp", "bmp")),
        _ => None,
    }
}

pub(super) fn load_image(bytes: &[u8]) -> Option<PreviewImage> {
    static IMAGES: OnceLock<ImageCache> = OnceLock::new();
    let (mime, extension) = image_kind(bytes)?;
    let cache = IMAGES.get_or_init(|| ImageCache::new(Arc::new(|| {})));
    Some(PreviewImage {
        image: cache.load(bytes),
        mime,
        extension,
    })
}

fn hex_height(byte_count: usize) -> f32 {
    (byte_count.div_ceil(ROW) as f32 * ROW_HEIGHT + 2.0 * HEX_PAD).min(HEX_VIEWPORT_MAX)
}

fn line(offset: usize, bytes: &[u8]) -> String {
    let mut line = format!("{offset:08x}  ");
    for b in bytes {
        write!(line, "{b:02x} ").expect("write String");
    }
    line.extend(std::iter::repeat_n(' ', 3 * (ROW - bytes.len())));
    line.push(' ');
    line.extend(bytes.iter().map(|b| match *b {
        33..=126 => char::from(*b),
        _ => '.',
    }));
    line
}

/// Feed only exact bytes revalidated from DataGrid::detail_binary under
/// the current owned field and modal lease, never a rendered cell string.
pub(super) fn render(
    bytes: &[u8],
    key: &str,
    dark: bool,
    save: Option<El>,
    picture: Option<&PreviewImage>,
) -> Option<El> {
    if bytes.len() > datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES {
        return None;
    }
    let k = kit(dark);
    let mut rows = col().w_full().min_w(0.0).shrink();
    for (index, chunk) in bytes.chunks(ROW).enumerate() {
        rows = rows.child(
            text(line(index * ROW, chunk))
                .key(format!("{key}-row-{index}"))
                .h(ROW_HEIGHT)
                .font(k.ty.mono.lh(ROW_HEIGHT))
                .color(k.c.text_base),
        );
    }
    let byte_count = t("detail.binaryByteCount").replace("{count}", &bytes.len().to_string());
    let picture = picture.filter(|preview| preview.image.error().is_none());
    let header = row()
        .key(format!("{key}-header"))
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(
            text(byte_count)
                .key(format!("{key}-size"))
                .font(rune::TextStyle::new(11.0, 400.0).lh(16.0))
                .color(k.c.text_muted),
        )
        .children(picture.map(|preview| {
            Badge::new(format!("{key}-kind"), preview.mime)
                .tone(BadgeTone::Accent)
                .build(dark)
        }))
        .child(el().min_w(0.0).grow(1.0))
        .children(save);
    Some(
        col()
            .key(key)
            .w_full()
            .gap(8.0)
            .min_w(0.0)
            .child(header)
            .children(picture.and_then(|preview| {
                preview.image.size().map(|[width, height]| {
                    col()
                        .key(format!("{key}-image-frame"))
                        .w_full()
                        .padding(8.0)
                        .center()
                        .radius(9.0)
                        .fill(k.c.surface_weak)
                        .border(1.0, k.c.border_base)
                        .child(
                            el().key(format!("{key}-image"))
                                .w_full()
                                .max_w(width as f32)
                                .h((height as f32).min(240.0))
                                .role("img")
                                .label(t("binaryViewer.imagePreview"))
                                .pixels_fit(preview.image.pixels(), SurfaceFit::Fit),
                        )
                })
            }))
            .child(
                col()
                    .key(format!("{key}-hex"))
                    .w_full()
                    .h(hex_height(bytes.len()))
                    .min_h(0.0)
                    .padding(HEX_PAD)
                    .radius(9.0)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.surface_weak)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(rows),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_body_fits_content_and_ascii_matches_reference_boundaries() {
        assert_eq!(hex_height(0), 16.0);
        assert_eq!(hex_height(3), 36.0);
        assert_eq!(hex_height(17), 56.0);
        assert_eq!(hex_height(4096), 360.0);
        assert!(line(0, &[0x20, 0x21, 0x7e, 0x7f]).ends_with(".!~."));
    }

    #[test]
    fn displays_original_byte_values_and_offsets_without_utf8_conversion() {
        let row = line(16, &[0x00, 0x80, 0xff, 0x41]);
        assert!(row.starts_with("00000010  00 80 ff 41 "));
        assert!(row.ends_with("...A"));
        assert!(render(&[], "test-binary", false, None, None).is_some());
        assert!(render(
            &vec![0; datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES + 1],
            "test-binary",
            false,
            None,
            None
        )
        .is_none());
        assert_eq!(
            image_kind(b"RIFF\0\0\0\0WEBP"),
            Some(("image/webp", "webp"))
        );
        assert_eq!(image_kind(b"RIFF\0\0\0\0WAVE"), None);
    }
}
