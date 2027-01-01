//! The authenticated workspace Object Browser: browse the actual typed
//! catalogue, read definitions, copy them, or explicitly open the authorized
//! SQL editor using the enclosing Native owner. No inline execution surrogate.
use crate::icons::ICON_REFRESH;
use crate::ui::copyable::CopyableError;
use crate::ui::prelude::*;
use crate::ui::spinner::{Spinner, SpinnerSize};
use datazen_ui_api::{native_navigator_objects::SchemaObject, ObjectKind};
use std::rc::Rc;

pub const ROOT_KEY: &str = "object-browser";
pub const TAB_PREFIX: &str = "object-browser-";
pub const ITEM_KEY: &str = "object-browser-item";
pub const LIST_KEY: &str = "object-browser-list";
pub const EDITOR_KEY: &str = "object-browser-editor";

pub const KINDS: [ObjectKind; 5] = [
    ObjectKind::Function,
    ObjectKind::Procedure,
    ObjectKind::Trigger,
    ObjectKind::Sequence,
    ObjectKind::Type,
];

pub fn kind_label(kind: ObjectKind) -> &'static str {
    t(match kind {
        ObjectKind::Function => "objects.function",
        ObjectKind::Procedure => "objects.procedure",
        ObjectKind::Trigger => "objects.trigger",
        ObjectKind::Sequence => "schemaTree.sequences",
        ObjectKind::Type => "schemaTree.types",
    })
}

pub struct ObjectBrowserVm {
    pub kind: ObjectKind,
    pub visible_kinds: Vec<ObjectKind>,
    // The actual driver receipt is owned once. Row callbacks retain this
    // immutable list/position without cloning every routine's identity.
    pub objects: Rc<Vec<SchemaObject>>,
    pub loading: bool,
    pub error: String,
    pub selected: Option<SchemaObject>,
    pub ddl: String,
    pub run_message: String,
}

impl ObjectBrowserVm {
    pub fn new(kind: ObjectKind, visible_kinds: Vec<ObjectKind>) -> Self {
        Self {
            kind,
            visible_kinds,
            objects: Rc::new(Vec::new()),
            loading: false,
            error: String::new(),
            selected: None,
            ddl: String::new(),
            run_message: String::new(),
        }
    }

    pub fn begin_load(&mut self, kind: ObjectKind) {
        self.kind = kind;
        self.selected = None;
        self.ddl.clear();
        self.objects = Rc::new(Vec::new());
        self.run_message.clear();
        self.loading = true;
        self.error.clear();
    }

    pub fn apply_load(&mut self, result: Result<Vec<SchemaObject>, String>) {
        self.loading = false;
        match result {
            Ok(objects) => {
                self.objects = Rc::new(objects);
                self.error.clear();
            }
            Err(message) => {
                self.objects = Rc::new(Vec::new());
                self.error = message;
            }
        }
    }

    pub fn select_object(&mut self, object: &SchemaObject) {
        self.selected = Some(object.clone());
        self.ddl.clear();
        self.run_message.clear();
    }

    pub fn apply_ddl(&mut self, result: Result<String, String>) {
        self.ddl = match result {
            Ok(text) => text,
            Err(message) => format!("-- {message}"),
        };
    }

    pub fn selection_label(&self) -> String {
        match &self.selected {
            Some(object) => format!("{} · {}", object.kind.as_str(), object.name),
            None => t("objects.pick").to_owned(),
        }
    }
}

pub enum ObjectBrowserAction {
    Load(ObjectKind),
    OpenObject {
        // Refer to the exact immutable result that rendered the row. Reloading
        // cannot silently redirect an old callback to a different position.
        objects: Rc<Vec<SchemaObject>>,
        position: usize,
    },
}

pub type ObjectBrowserActionFn<S> = Rc<dyn Fn(&mut S, ObjectBrowserAction) + 'static>;

pub fn build<S: 'static>(
    vm: &ObjectBrowserVm,
    on_action: &ObjectBrowserActionFn<S>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut root = layout::full_row(ROOT_KEY).fit_height().min_w(0.0);
    let mut tabs = layout::flexible_row("object-browser-tabs")
        .scroll_x()
        .gap(4.0)
        .center_y()
        .px(8.0)
        .py(8.0);
    for &kind in &vm.visible_kinds {
        let active = kind == vm.kind;
        let load = Rc::clone(on_action);
        tabs = tabs.child(
            crate::ui::button::action(
                format!("{TAB_PREFIX}{}", kind.as_str()),
                kind_label(kind).to_owned(),
            )
            .h(24.0)
            .center()
            .radius(4.0)
            .fill(if active {
                k.alpha(k.c.text_accent, 0.15)
            } else {
                rune::Color::TRANSPARENT
            })
            .child(
                text(kind_label(kind))
                    .font(k.ty.text_xsmall)
                    .color(if active {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    }),
            )
            .on_press(move |state: &mut S| load(state, ObjectBrowserAction::Load(kind))),
        );
    }

    let refresh = Rc::clone(on_action);
    let kind = vm.kind;
    let count_row = layout::aligned_row("object-browser-count-row", 8.0)
        .justify_between()
        .px(8.0)
        .py(4.0)
        .child(typography::caption(k, vm.objects.len().to_string()).key("object-browser-count"))
        .child(
            crate::ui::button::small(String::new(), ButtonVariant::Ghost)
                .icon(&ICON_REFRESH)
                .build_keyed(k, "object-browser-refresh")
                .label(t("connWin.refresh"))
                .on_press(move |state: &mut S| refresh(state, ObjectBrowserAction::Load(kind))),
        );
    let mut list = layout::pane(LIST_KEY)
        .min_w(0.0)
        .clip_soft(0.0)
        .scroll(rune::ScrollSpec::default());
    if vm.loading {
        list = list.child(
            layout::aligned_row("object-browser-loading", 8.0)
                .px(12.0)
                .py(8.0)
                .child(
                    Spinner::new("object-browser-spinner")
                        .size(SpinnerSize::Md)
                        .build(dark),
                )
                .child(
                    typography::secondary(k, t("common.loading"))
                        .key("object-browser-loading-text"),
                ),
        );
    }
    list.push_if(!vm.error.is_empty(), || {
        CopyableError::new("object-browser-error", vm.error.clone())
            .build::<S>(k)
            .px(12.0)
            .py(8.0)
    });
    list.push_if(
        !vm.loading && vm.objects.is_empty() && vm.error.is_empty(),
        || {
            layout::full_row("object-browser-empty")
                .px(12.0)
                .py(12.0)
                .child(
                    typography::secondary(k, t("objects.empty")).key("object-browser-empty-text"),
                )
        },
    );
    for (at, object) in vm.objects.iter().enumerate() {
        list = list.child(object_row(object, at, vm, on_action, dark));
    }
    root = root.child(
        col()
            .key("object-browser-aside")
            .w(256.0)
            .shrink()
            .min_h(0.0)
            .fill(k.c.layer_02)
            .child(tabs)
            .child(count_row)
            .child(list),
    );

    let mut editor = layout::pane(EDITOR_KEY).min_w(0.0);
    let mut ddl_layer = Vec::new();
    crate::views::ddl_view::build_snapshot::<S>(&vm.ddl, None, dark, &mut ddl_layer);
    for element in ddl_layer {
        editor = editor.child(element);
    }
    let mut detail = layout::split_column("object-browser-detail")
        .min_h(0.0)
        .child(
            layout::full_row("object-browser-detail-header")
                .h(36.0)
                .min_w(0.0)
                .center_y()
                .gap(8.0)
                .px(12.0)
                .child(
                    typography::secondary(k, vm.selection_label())
                        .key("object-browser-selection")
                        .truncate()
                        .min_w(0.0),
                )
                .child(row().flex_width()),
        )
        .child(editor);
    if !vm.run_message.is_empty() {
        detail = detail.child(
            layout::full_row("object-browser-message")
                .px(12.0)
                .py(4.0)
                .child(
                    typography::caption(k, vm.run_message.as_str())
                        .key("object-browser-message-text")
                        .wrap_anywhere(),
                ),
        );
    }
    root.child(detail)
}

fn object_row<S: 'static>(
    object: &SchemaObject,
    at: usize,
    vm: &ObjectBrowserVm,
    on_action: &ObjectBrowserActionFn<S>,
    dark: bool,
) -> El {
    let k = kit(dark);
    // All six object fields are part of the shared identity, including routine
    // signature and trigger target. No JSON key reconstruction is necessary.
    let active = vm.selected.as_ref() == Some(object);
    let mut row_el = col()
        .key(format!("{ITEM_KEY}-{at}"))
        .role("button")
        .focusable(true)
        .fit_width()
        .gap(2.0)
        .px(12.0)
        .py(6.0)
        .fill(if active {
            k.c.surface_raised
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(k.c.surface_raised)
        .child(
            text(&object.name)
                .key(format!("{ITEM_KEY}-name-{at}"))
                .font(k.ty.text_small)
                .color(if active { k.c.text_base } else { k.c.text_weak })
                .truncate()
                .fit_width(),
        );
    row_el.push_some(object.signature.as_ref(), |signature| {
        typography::caption(k, format!("({signature})"))
            .key(format!("{ITEM_KEY}-signature-{at}"))
            .truncate()
    });
    row_el.push_some(object.schema.as_deref(), |schema| {
        typography::caption(k, schema).key(format!("{ITEM_KEY}-schema-{at}"))
    });
    if at == 0 {
        row_el = row_el.child(rune::row().key(ITEM_KEY).size(0.0, 0.0).a11y_hidden());
    }
    let objects = Rc::clone(&vm.objects);
    let open = Rc::clone(on_action);
    row_el.on_press(move |state: &mut S| {
        open(
            state,
            ObjectBrowserAction::OpenObject {
                objects: Rc::clone(&objects),
                position: at,
            },
        );
    })
}
