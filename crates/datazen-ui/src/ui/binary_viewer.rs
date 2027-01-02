
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use rune::El;
use rune_kit::Kit;

pub const DEFAULT_ROW_BYTES: usize = 16;
pub const MAX_HEX_ROWS: usize = 4096;

pub struct BinaryViewer {
    key: String,
    bytes: Vec<u8>,
    row_bytes: usize,
    grow: bool,
    height: Option<f32>,
}

impl BinaryViewer {
    pub fn new(key: impl Into<String>, bytes: &[u8]) -> Self {
        Self {
            key: key.into(),
            bytes: bytes.to_vec(),
            row_bytes: DEFAULT_ROW_BYTES,
            grow: false,
            height: None,
        }
    }

    pub fn row_bytes(mut self, n: usize) -> Self {
        self.row_bytes = n.max(1);
        self
    }

    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    crate::ui::setters! {
        pub height: f32 => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let mut body = layout::pane(format!("{}-hex", self.key))
            .max_h(360.0)
            .gap(0.0)
            .scroll(rune::ScrollSpec::default());

        if !self.bytes.is_empty() {
            let row_bytes = self.row_bytes;
            let total_rows = (self.bytes.len() + row_bytes - 1) / row_bytes;
            let shown_rows = total_rows.min(MAX_HEX_ROWS);
            for i in 0..shown_rows {
                let start = i * row_bytes;
                let end = (start + row_bytes).min(self.bytes.len());
                let slice = &self.bytes[start..end];
                body = body.child(self.build_row(k, i, start, slice, row_bytes));
            }
            if total_rows > shown_rows {
                body = body.child(
                    typography::caption(
                        k,
                        format!("… truncated: showing {shown_rows} of {total_rows} rows"),
                    )
                    .key(format!("{}-hex-truncated", self.key)),
                );
            }
        }

        let mut root = layout::full_column(self.key.clone())
            .framed(k, k.radius.md, k.c.layer_01)
            .padding(8.0)
            .child(body);
        if self.grow {
            root = root.flex_height();
        }
        if let Some(h) = self.height {
            root = root.h(h);
        }
        root
    }

    fn build_row(&self, k: &Kit, i: usize, offset: usize, slice: &[u8], row_bytes: usize) -> El {
        let offset_text = format!("{offset:08x}");
        let mut hex = String::new();
        let mut ascii = String::with_capacity(slice.len());
        for j in 0..row_bytes {
            if j < slice.len() {
                hex.push_str(&format!("{:02x} ", slice[j]));
                ascii.push(ascii_gutter(slice[j]));
            } else {
                hex.push_str("   ");
            }
        }
        let hex = hex.trim_end().to_owned();

        layout::full_row(format!("{}-line-{i}", self.key))
            .items_start()
            .gap(12.0)
            .child(typography::muted_code(k, offset_text).key(format!("{}-offset-{i}", self.key)))
            .child(typography::code(k, hex).key(format!("{}-hex-bytes-{i}", self.key)))
            .child(typography::muted_code(k, ascii).key(format!("{}-ascii-{i}", self.key)))
    }
}

fn ascii_gutter(byte: u8) -> char {
    if (0x21..=0x7e).contains(&byte) {
        byte as char
    } else {
        '.'
    }
}
