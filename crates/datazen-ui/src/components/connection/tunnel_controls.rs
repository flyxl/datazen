//! Shared controls for the connection and saved tunnel editors.
use crate::ui::layout::Flexible;
use std::rc::Rc;

use crate::ui::{label::Label, prelude::*, select::Select};
use rune::TextEdit;

pub(super) type EditFn<S> = Rc<dyn Fn(&mut S) -> &mut TextEdit>;
pub(super) type BoolFn<S> = Rc<dyn Fn(&mut S) -> &mut bool>;

pub(super) fn field_pair(left: El, right: El) -> El {
    let half = |field| col().flex_width().child(field);
    row()
        .w_full()
        .gap(12.0)
        .child(half(left))
        .child(half(right))
}

fn labelled(key: &str, label: &str, required: bool, field: El, dark: bool) -> El {
    layout::stack(format!("{key}-block"), 4.0)
        .child(
            Label::new(format!("{key}-label"), t(label))
                .required(required)
                .build(dark),
        )
        .child(field)
}

pub(super) enum Input {
    Required,
    Optional,
    Secret,
}

pub(super) fn field_block<S: 'static>(
    key: &str,
    label: &str,
    placeholder: &str,
    value: &TextEdit,
    edit: EditFn<S>,
    input: Input,
    dark: bool,
) -> El {
    let mut field = TextField::standard(key, value)
        .height(40.0)
        .pad_x(10.0)
        .placeholder(placeholder)
        .on_edit(rune::edit_access(move |s: &mut S| edit(s)));
    if matches!(input, Input::Secret) {
        field = field.secure();
    }
    labelled(
        key,
        label,
        matches!(input, Input::Required),
        field.build(dark),
        dark,
    )
}

pub(super) struct Choice<'a, S, T> {
    pub key: &'a str,
    pub label: &'a str,
    pub required: bool,
    pub options: [(&'a str, &'a str); 2],
    pub current: &'a str,
    pub open: bool,
    pub access: Option<BoolFn<S>>,
    pub choose: Option<Rc<dyn Fn(&mut S, T)>>,
    pub decode: fn(&str) -> T,
}

impl<S: 'static, T: 'static> Choice<'_, S, T> {
    /// A read-only instance has no accessor and cannot dispatch a change.
    pub(super) fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let mut select = Select::from_pairs(self.key, self.options)
            .selected(self.current)
            .label(t(self.label));
        let decode = self.decode;
        if let Some(access) = self.access {
            let show = access.clone();
            let hide = access.clone();
            select = select
                .open(self.open)
                .on_toggle(move |s: &mut S| *show(s) = true)
                .on_close(move |s: &mut S| *hide(s) = false);
            if let Some(choose) = self.choose {
                select = select.on_choose(move |s: &mut S, value, _| {
                    choose(s, decode(value));
                    *access(s) = false;
                });
            }
        } else {
            select = select.on_toggle(|_: &mut S| {});
        }
        labelled(
            self.key,
            self.label,
            self.required,
            select.build(kit(dark), layer).h(36.0),
            dark,
        )
    }
}
