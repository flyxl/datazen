//! The real Navigator object tab. The shared typed object carries its exact
//! database identity; the host-owned definition receipt is read-only here.
//! Writable object editing continues through the authorized SQL editor route.
use crate::icons::{ICON_PLAY, ICON_REFRESH};
use crate::ui::prelude::*;
use crate::ui::spinner::{Spinner, SpinnerSize};
use datazen_ui_api::{native_navigator_objects::SchemaObject, ObjectKind};
use std::rc::Rc;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectDefinition {
    pub ddl: Rc<String>,
    pub loading: bool,
}

impl ObjectDefinition {
    pub fn begin_load(&mut self) {
        self.loading = true;
    }

    pub fn apply_ddl(&mut self, result: Result<String, String>) {
        self.loading = false;
        self.ddl = super::ddl_view::definition_text(result);
    }
}

fn kind_label(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Function => t("objects.function"),
        ObjectKind::Procedure => t("objects.procedure"),
        ObjectKind::Trigger => t("objects.trigger"),
        ObjectKind::Sequence => "sequence",
        ObjectKind::Type => "type",
    }
}

pub fn build_read_only<S: 'static>(
    object: &SchemaObject,
    definition: &ObjectDefinition,
    on_refresh: impl Fn(&mut S) + 'static,
    dark: bool,
) -> El {
    let k = kit(dark);
    let title = match object.schema.as_deref().filter(|schema| !schema.is_empty()) {
        Some(schema) => format!("{} · {}.{}", kind_label(object.kind), schema, object.name),
        None => format!("{} · {}", kind_label(object.kind), object.name),
    };
    let refresh = crate::ui::button::small("", ButtonVariant::Ghost)
        .icon(&ICON_REFRESH)
        .build_keyed(k, "db-object-refresh")
        .on_press(on_refresh);
    // The original read-only tab displays this disabled affordance. Do not
    // allocate an unreachable Execute closure or emit a simulated command.
    let execute = crate::ui::button::small(t("query.execute"), ButtonVariant::Contrast)
        .icon(&ICON_PLAY)
        .disabled(true)
        .build_keyed(k, "db-object-execute");
    layout::full_column("db-object-view")
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .gap(0.0)
        .child(
            layout::full_row("db-object-header")
                .h(36.0)
                .min_w(0.0)
                .center_y()
                .gap(8.0)
                .child(text(title).key("db-object-title").wrap())
                .child(row().flex_width())
                .child(refresh)
                .child(execute),
        )
        .child(if definition.loading {
            layout::full_row("db-object-loading")
                .flex_height()
                .center()
                .child(
                    Spinner::new("db-object-spinner")
                        .size(SpinnerSize::Lg)
                        .build(dark),
                )
        } else {
            layout::pane("db-object-editor")
                .min_w(0.0)
                .child(super::ddl_view::object_snapshot::<S>(&definition.ddl, dark))
        })
}
