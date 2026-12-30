//! Visible field label.
//!
//! Ported from `packages/ui/src/Label.tsx` (text label with optional required
//! marker). Rune has no `for/id` DOM linkage; accessible naming is carried by
//! associated controls (e.g. `TextField::label(...)` in `ui/field.rs`). This
//! component provides the visible label row and does not duplicate control
//! accessible-name wiring.
//!
//! ## Key convention
//!
//! | part     | key              |
//! |----------|------------------|
//! | root     | `<key>`          |
//! | text     | `<key>-text`     |
//! | required | `<key>-required` |
//! | hint     | `<key>-hint`     |

use crate::ui::typography;
use crate::ui::typography::KitText;
use rune::{row, El};

pub struct Label {
    key: String,
    text: String,
    required: bool,
    hint: Option<String>,
}

impl Label {
    pub fn new(key: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            text: text.into(),
            required: false,
            hint: None,
        }
    }

    crate::ui::setters! {
        pub required: bool;
        pub hint: impl Into<String> => Into::into => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let mut root = crate::ui::layout::stack(self.key.clone(), 2.0);
        let mut line = row()
            .w_full()
            .items_center()
            .gap(2.0)
            .child(typography::caption(k, self.text).key(format!("{}-text", self.key)));
        if self.required {
            line =
                line.child(typography::error_caption(k, "*").key(format!("{}-required", self.key)));
        }
        root = root.child(line);
        if let Some(hint) = self.hint {
            root = root.child(
                k.faint_text(hint, k.ty.small)
                    .key(format!("{}-hint", self.key)),
            );
        }
        root
    }
}
