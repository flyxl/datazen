
use crate::ui::prelude::*;
use rune::TextEdit;

use crate::ui::select::Select;
use crate::ui::slider::Slider;
use crate::ui::toggle::Switch;
use crate::ui::tooltip::Tooltip;
use crate::views::settings::ai::model_profile_form::{
    ModelFormSelect, ModelProfileForm, LABEL_MIN_H, LABEL_W, MONO_XS,
};

const TEXT_11: TextStyle = TextStyle::new(11.0, 400.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LocalCliField {
    Path,
    Workspace,
}

impl<'a, S: 'static> ModelProfileForm<'a, S> {
    pub(super) fn setting_row(&self, label: &str, control: El, k: &Kit) -> El {
        let key = format!("{}-row-{}", self.key, row_key_of(label));
        layout::full_row(key.clone())
            .gap(16.0)
            .items_start()
            .child(
                col()
                    .key(format!("{key}-label"))
                    .w(LABEL_W)
                    .min_h(LABEL_MIN_H)
                    .center_y()
                    .child(k.muted_text(label.to_owned(), k.ty.body)),
            )
            .child(
                col()
                    .key(format!("{key}-control"))
                    .flex_width()
                    .child(control),
            )
    }

    pub(super) fn toggle_row(
        &self,
        key: String,
        label: &str,
        hint: &str,
        checked: bool,
        on_toggle: fn(&mut S),
        k: &Kit,
        layer: &mut Vec<El>,
    ) -> El {
        let mut switch = Switch::new(key.clone(), checked)
            .label(label.to_owned())
            .hide_label();
        switch = switch.on_toggle(move |state: &mut S| (on_toggle)(state));
        let mark = row()
            .key(format!("{key}-hint-mark"))
            .size(16.0, 16.0)
            .center()
            .outlined(k, 8.0)
            .child(k.muted_text("?", TEXT_11));
        let tooltip = Tooltip::new(format!("{key}-hint"))
            .trigger(mark)
            .text(hint.to_owned())
            .build(k, layer);
        layout::aligned_row(format!("{key}-row"), 16.0)
            .justify_between()
            .child(
                layout::control_group(format!("{key}-label"), 4.0)
                    .child(k.muted_text(label.to_owned(), k.ty.body))
                    .child(tooltip),
            )
            .child(switch.build(k))
    }

    pub(super) fn text_field(
        &self,
        key: impl Into<String>,
        edit: &TextEdit,
        placeholder: &str,
        access: fn(&mut S) -> &mut TextEdit,
        k: &Kit,
    ) -> El {
        let field = TextField::standard(key, edit)
            .height(self.input_height())
            .placeholder(placeholder);
        self.bind_edit(field, access).build(k.dark)
    }

    pub(super) fn cli_field(
        &self,
        key: &str,
        edit: &TextEdit,
        placeholder: &str,
        field: LocalCliField,
        k: &Kit,
    ) -> El {
        let draft_mut = self.slots.draft_mut;
        let path_access = self.slots.cli_path_edit;
        let workspace_access = self.slots.cli_workspace_edit;
        let field_el = TextField::standard(key.to_owned(), edit)
            .height(self.input_height())
            .placeholder(placeholder);
        let field_el = match field {
            LocalCliField::Path => field_el.on_edit(move |state: &mut S| {
                (draft_mut)(state).note_cli_path_edit();
                (path_access)(state)
            }),
            LocalCliField::Workspace => field_el.on_edit(move |state: &mut S| {
                (draft_mut)(state).note_cli_path_edit();
                (workspace_access)(state)
            }),
        };
        field_el.build(k.dark)
    }

    pub(super) fn select_field<'b>(
        &self,
        key: impl Into<String>,
        choices: impl IntoIterator<Item = (&'b str, &'b str)>,
        selected: &str,
        label: &str,
        which: ModelFormSelect,
        s: &S,
        k: &Kit,
        layer: &mut Vec<El>,
        on_choose: impl Fn(&mut S, &str) + Clone + 'static,
    ) -> El {
        let slots = self.slots;
        let mut current = None;
        let options = choices.into_iter().inspect(|&(id, name)| {
            if id == selected {
                current = Some(name);
            }
        });
        let select = Select::from_pairs(key, options)
            .current(current)
            .label(label)
            .exclusive(s, which, slots.open, slots.set_open, on_choose);
        select.build(k, layer).h(
            if self.variant == super::model_profile_form::FormVariant::Inline {
                36.0
            } else {
                self.input_height()
            },
        )
    }

    pub(super) fn slider_row(
        &self,
        k: &Kit,
        suffix: &str,
        label: &str,
        value: f64,
        range: std::ops::RangeInclusive<u32>,
        step: u32,
        value_w: f32,
        on_change: impl Fn(&mut S, f64) + 'static,
    ) -> El {
        let key = format!("{}-{suffix}", self.key);
        let (min, max) = range.into_inner();
        let slider = Slider::new(key.clone(), value)
            .min(min.into())
            .max(max.into())
            .step(step.into())
            .on_change(on_change)
            .build(k.dark);
        let control = layout::aligned_row(format!("{key}-slider-row"), 12.0)
            .child(layout::split_column(format!("{key}-track-col")).child(slider))
            .child(
                k.base_text(format!("{}", value as i64), MONO_XS.mono())
                    .key(format!("{key}-value"))
                    .w(value_w),
            );
        self.setting_row(&format!("{label} ({min}-{max})"), control, k)
    }

    pub(super) fn bind_edit<'b>(
        &self,
        field: TextField<'b>,
        access: fn(&mut S) -> &mut TextEdit,
    ) -> TextField<'b> {
        let field = field.on_edit(move |state: &mut S| (access)(state));
        match self.on_catalog_draft_edit {
            Some(on_change) => field.on_change(move |state: &mut S, _| on_change(state)),
            None => field,
        }
    }
}

fn row_key_of(label: &str) -> String {
    label
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '-' })
        .collect()
}
