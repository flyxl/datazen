
use rune::{col, El};

use crate::ui::kit::kit;

pub struct StatusBar {
    key: String,
    left: Option<El>,
    right: Option<El>,
}

impl StatusBar {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            left: None,
            right: None,
        }
    }

    crate::ui::setters! {
        pub left: El => Some;
        pub right: El => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let key = self.key;
        crate::ui::layout::full_row(key.clone())
            .h(40.0)
            .min_h(40.0)
            .items_center()
            .justify_between()
            .gap(12.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .px(16.0)
            .child(
                col()
                    .key(format!("{key}-left"))
                    .min_w(0.0)
                    .items_start()
                    .child(self.left.unwrap_or_else(rune::el)),
            )
            .child(
                col()
                    .key(format!("{key}-right"))
                    .items_start()
                    .child(self.right.unwrap_or_else(rune::el)),
            )
    }
}
