

use rune::{el, icon, El};

use crate::icons::ICON_CHECK;
use crate::ui::kit::kit;
use crate::ui::typography::KitText;

pub struct ExportSuccessPanel {
    key: String,
    message: String,
}

impl ExportSuccessPanel {
    pub fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
        }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let key = self.key;
        crate::ui::layout::full_column(key.clone())
            .py(24.0)
            .items_center()
            .gap(8.0)
            .child(
                el().key(format!("{key}-icon"))
                    .size(48.0, 48.0)
                    .radius(24.0)
                    .center()
                    .fill(k.alpha(k.c.success.fg, 0.15))
                    .child(
                        icon(&ICON_CHECK, 24.0)
                            .key("icon")
                            .color(k.c.success.fg)
                            .a11y_hidden(),
                    ),
            )
            .child(
                k.base_text(self.message, k.ty.body_medium)
                    .key(format!("{key}-message")),
            )
    }
}
