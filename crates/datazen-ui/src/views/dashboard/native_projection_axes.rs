//! Scoped axis controls for the bounded Native Dashboard projection.
//!
//! The view never changes the displayed config itself or writes to storage.
//! Its owner applies each typed edit to the identity/revision used to build
//! the view. A picker is transient and must be cleared on scope/overlay loss.

use std::rc::Rc;

use rune::{col, row, text, El, ScrollSpec, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::{
    i18n::t,
    icons,
    ui::{dialog::focused_enter, select::Select},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AxisPicker {
    X,
    Y(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AxisPopup {
    Open(AxisPicker),
    Close(AxisPicker),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AxisEdit {
    X(Option<String>),
    ReplaceY {
        row: usize,
        expected: String,
        field: String,
    },
    AddY(String),
    RemoveY {
        row: usize,
        expected: String,
    },
}

/// Ordered authoritative numeric columns and current effective configuration.
/// Includes the physical PK in `fields`, allowed as either X or Y.
/// Empty, duplicate or unoffered selected values fail closed.
pub(super) struct AxisView<'a> {
    pub key_prefix: &'a str,
    pub fields: &'a [String],
    pub x_axis: Option<&'a str>,
    pub y_axes: &'a [String],
    pub open: Option<AxisPicker>,
    pub busy: bool,
}

fn offered(fields: &[String], name: &str) -> bool {
    fields.iter().any(|field| field == name)
}

fn eligible(fields: &[String], x: Option<&str>, ys: &[String]) -> bool {
    !fields.is_empty()
        && !ys.is_empty()
        && fields
            .iter()
            .enumerate()
            .all(|(at, name)| !name.is_empty() && !offered(&fields[..at], name))
        && x.is_none_or(|x| offered(fields, x))
        && ys
            .iter()
            .enumerate()
            .all(|(at, y)| offered(fields, y) && !offered(&ys[..at], y))
}

impl AxisView<'_> {
    fn available_y(&self, editing: Option<usize>) -> Vec<&str> {
        self.fields
            .iter()
            .filter_map(|field| {
                (!self
                    .y_axes
                    .iter()
                    .enumerate()
                    .any(|(at, used)| Some(at) != editing && used == field))
                .then_some(field.as_str())
            })
            .collect()
    }
}

type Edit<S> = Rc<dyn Fn(&mut S, &mut Tx, AxisEdit)>;
type Popup<S> = Rc<dyn Fn(&mut S, AxisPopup)>;

pub(super) fn editor<S: 'static>(
    view: AxisView<'_>,
    on_popup: impl Fn(&mut S, AxisPopup) + 'static,
    on_edit: impl Fn(&mut S, &mut Tx, AxisEdit) + 'static,
    k: &Kit,
    layers: &mut Vec<El>,
) -> Option<El> {
    if !eligible(view.fields, view.x_axis, view.y_axes) {
        return None;
    }
    let popup: Popup<S> = Rc::new(on_popup);
    let edit: Edit<S> = Rc::new(on_edit);
    let key = |suffix: &str| format!("{}-axis-{suffix}", view.key_prefix);
    let x_options: Vec<(String, Option<AxisEdit>)> = std::iter::once((
        t("chart.autoIndex").to_owned(),
        view.x_axis.map(|_| AxisEdit::X(None)),
    ))
    .chain(view.fields.iter().map(|field| {
        (
            format!("{field} (numeric)"),
            (view.x_axis != Some(field.as_str())).then(|| AxisEdit::X(Some(field.clone()))),
        )
    }))
    .collect();
    let x_selected = view
        .x_axis
        .map(|axis| format!("{axis} (numeric)"))
        .unwrap_or_else(|| t("chart.autoIndex").to_owned());
    let x = picker(
        &view,
        AxisPicker::X,
        key("x"),
        t("chart.xAxis").to_owned(),
        &x_selected,
        x_options,
        &popup,
        &edit,
        k,
        layers,
    );

    let mut ys = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(caption(t("chart.yAxis"), k));
    for (at, y) in view.y_axes.iter().enumerate() {
        let options = view
            .available_y(Some(at))
            .into_iter()
            .map(|field| {
                (
                    field.to_owned(),
                    (field != y.as_str()).then(|| AxisEdit::ReplaceY {
                        row: at,
                        expected: y.clone(),
                        field: field.to_owned(),
                    }),
                )
            })
            .collect();
        let select = picker(
            &view,
            AxisPicker::Y(at),
            key(&format!("y-{at}")),
            format!("{} {}", t("chart.yAxis"), at + 1),
            y,
            options,
            &popup,
            &edit,
            k,
            layers,
        );
        let mut controls = row()
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .center_y()
            .child(col().grow(1.0).min_w(0.0).child(select));
        if view.y_axes.len() > 1 {
            controls = controls.child(remove(
                key(&format!("remove-y-{at}")),
                t("dashboard.projectionRemoveSeries").replace("{field}", y),
                view.busy,
                AxisEdit::RemoveY {
                    row: at,
                    expected: y.clone(),
                },
                &edit,
                k,
            ));
        }
        ys = ys.child(controls);
    }
    // Add the first unused numeric field in schema order, like React. It
    // does not re-order already-selected fields or remove an overlapping X.
    if let Some(next) = view.available_y(None).first() {
        ys = ys.child(action(
            key("add-y"),
            t("chart.addSeries").to_owned(),
            &icons::ICON_PLUS,
            view.busy,
            AxisEdit::AddY((*next).to_owned()),
            &edit,
            k,
        ));
    }
    Some(
        col()
            .key(key("panel"))
            .w(208.0)
            .shrink()
            .h_full()
            .min_h(0.0)
            .fill(k.c.layer_02)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .child(
                row()
                    .w_full()
                    .h(28.0)
                    .shrink()
                    .px(12.0)
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                    .child(
                        text(t("chart.configPanel"))
                            .font(k.ty.text_xsmall_medium)
                            .color(k.c.text_base),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .gap(12.0)
                    .padding(12.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        col()
                            .w_full()
                            .gap(4.0)
                            .child(caption(t("chart.xAxis"), k))
                            .child(x),
                    )
                    .child(ys),
            ),
    )
}

fn caption(label: &str, k: &Kit) -> El {
    text(label.to_owned())
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .truncate()
}

#[allow(clippy::too_many_arguments)]
fn picker<S: 'static>(
    view: &AxisView<'_>,
    which: AxisPicker,
    key: String,
    label: String,
    current: &str,
    choices: Vec<(String, Option<AxisEdit>)>,
    popup: &Popup<S>,
    edit: &Edit<S>,
    k: &Kit,
    layers: &mut Vec<El>,
) -> El {
    let labels: Vec<&str> = choices.iter().map(|(shown, _)| shown.as_str()).collect();
    let is_open = !view.busy && view.open == Some(which);
    let (toggle, close, dismiss, emit) =
        (popup.clone(), popup.clone(), popup.clone(), edit.clone());
    Select::new(key, &labels)
        .current(Some(current))
        .label(label)
        .open(is_open)
        .disabled(view.busy)
        .on_toggle(move |s: &mut S| {
            toggle(
                s,
                if is_open {
                    AxisPopup::Close(which)
                } else {
                    AxisPopup::Open(which)
                },
            )
        })
        .on_close(move |s: &mut S| close(s, AxisPopup::Close(which)))
        .on_choose(move |s: &mut S, label, tx| {
            dismiss(s, AxisPopup::Close(which));
            if let Some((_, Some(intent))) = choices.iter().find(|(shown, _)| shown == label) {
                emit(s, tx, intent.clone());
            }
        })
        .build(k, layers)
}

fn remove<S: 'static>(
    key: String,
    title: String,
    disabled: bool,
    intent: AxisEdit,
    edit: &Edit<S>,
    k: &Kit,
) -> El {
    // The field and remove control share one row. A full text label consumes
    // most of this responsive column; keep the full target in the accessible
    // name while reserving the same square regardless of language/name length.
    let button = IconButton::new(&icons::ICON_X)
        .label(title)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular);
    if disabled {
        return button.disabled(true).build(k).key(key).min_w(24.0);
    }
    let (cb, pointer_intent) = (edit.clone(), intent.clone());
    let button = button
        .on_press_tx(move |s: &mut S, tx| cb(s, tx, pointer_intent.clone()))
        .build(k)
        .key(key.clone())
        .min_w(24.0);
    let cb = edit.clone();
    focused_enter(button, key, move |s: &mut S, tx| cb(s, tx, intent.clone()))
}

fn action<S: 'static>(
    key: String,
    title: String,
    icon: &'static rune::Icon,
    disabled: bool,
    intent: AxisEdit,
    edit: &Edit<S>,
    k: &Kit,
) -> El {
    let button = Button::new(title)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small);
    if disabled {
        return button.disabled(true).build(k).key(key);
    }
    let (cb, pointer_intent) = (edit.clone(), intent.clone());
    let button = button
        .on_press_tx(move |s: &mut S, tx| cb(s, tx, pointer_intent.clone()))
        .build(k)
        .key(key.clone());
    let cb = edit.clone();
    focused_enter(button, key, move |s, tx| cb(s, tx, intent.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(fields: &[&str]) -> Vec<String> {
        fields.iter().map(|f| (*f).to_owned()).collect()
    }

    #[test]
    fn y_options_preserve_provider_order_and_allow_the_x_column() {
        let fields = names(&["id", "amount", "fee"]);
        let y_axes = names(&["fee", "amount"]);
        let view = AxisView {
            key_prefix: "synthetic-axis",
            fields: &fields,
            x_axis: Some("id"),
            y_axes: &y_axes,
            open: None,
            busy: false,
        };
        assert!(eligible(&fields, view.x_axis, &y_axes));
        assert_eq!(view.available_y(None), ["id"]);
        assert_eq!(view.available_y(Some(0)), ["id", "fee"]);
        assert_eq!(view.available_y(Some(1)), ["id", "amount"]);
        assert!(eligible(&fields, Some("id"), &names(&["id"])));
    }

    #[test]
    fn unknown_or_duplicate_and_empty_y_are_not_editable() {
        let f = names(&["id", "amount"]);
        assert!(!eligible(&f, None, &[]));
        assert!(!eligible(&f, Some("stale"), &names(&["id"])));
        assert!(!eligible(&f, None, &names(&["id", "id"])));
        assert!(!eligible(&names(&["id", "id"]), None, &names(&["id"])));
    }
}
