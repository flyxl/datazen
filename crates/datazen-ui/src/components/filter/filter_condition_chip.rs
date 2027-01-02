

use crate::ui::prelude::*;
use rune::{Color, Key, KeyEvent};

use crate::icons::ICON_X;

use super::filter_types::FilterCondition;

pub fn condition_summary(filter: &FilterCondition) -> String {
    super::filter_labels::condition_summary(filter)
}

pub struct FilterConditionChip {
    key: String,
    condition: FilterCondition,
    disabled: bool,
    edit: Option<Box<dyn FnOnce(El) -> El>>,
    remove: Option<Box<dyn FnOnce(El) -> El>>,
}

impl FilterConditionChip {
    pub fn new(key: impl Into<String>, condition: FilterCondition) -> FilterConditionChip {
        FilterConditionChip {
            key: key.into(),
            condition,
            disabled: false,
            edit: None,
            remove: None,
        }
    }

    crate::ui::setters! {
        pub disabled: bool;
    }

    pub fn on_edit<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.edit = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }

    pub(crate) fn on_edit_tx<S: 'static>(
        mut self,
        f: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
    ) -> Self {
        let key = format!("{}-edit", self.key);
        self.edit = Some(Box::new(move |e| crate::ui::dialog::on_activate(e, key, f)));
        self
    }

    pub fn on_remove<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.remove = Some(Box::new(move |e: El| {
            let key_f = f.clone();
            e.on_press(f)
                .on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut rune::Tx| {
                    if ev.key == Key::Enter {
                        key_f(s);
                        true
                    } else {
                        false
                    }
                })
        }));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let label = condition_summary(&self.condition);
        let accent = k.c.text_accent;
        let edit_label = label.clone();
        let remove_label = t("filter.remove");

        let mut edit = button::small(label, ButtonVariant::Ghost)
            .disabled(self.disabled)
            .help(t("filter.editCondition"))
            .label_with(move |font, _ink| styled_text(edit_label.clone(), font, accent).truncate())
            .build_keyed(k, format!("{}-edit", self.key))
            .shrink()
            .max_w(300.0);
        if let Some(act) = self.edit {
            if !self.disabled {
                edit = act(edit);
            }
        }

        let mut remove = row()
            .role("button")
            .size(16.0, 16.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .label(remove_label)
            .help(remove_label)
            .child(
                icon(&ICON_X, 12.0)
                    .key("icon")
                    .color(k.alpha(k.c.text_accent, 0.8))
                    .a11y_hidden(),
            )
            .focusable(!self.disabled)
            .key(format!("{}-remove", self.key));
        if self.disabled {
            remove = remove.disabled(true).layer_opacity(0.5);
        }
        if let Some(act) = self.remove {
            if !self.disabled {
                remove = act(remove);
            }
        }

        let mut chip = row()
            .key(self.key)
            .self_start()
            .min_w(0.0)
            .gap(2.0)
            .center_y()
            .radius(999.0)
            .pl(8.0)
            .pr(2.0)
            .py(2.0)
            .max_w(560.0)
            .disabled(self.disabled)
            .fill(Color::TRANSPARENT)
            .child(edit);
        chip = chip.child(remove);
        chip.fill(k.alpha(k.c.bg_accent, 0.10))
            .border(1.0, k.alpha(k.c.bg_accent, 0.30))
    }
}
