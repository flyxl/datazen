//! Database object detail view, ported from
//! `packages/frontend/src/windows/connection/DatabaseObjectView.tsx`.
//!
//! React loads the object's DDL through `databaseCommands.getObjectDdl`, shows
//! it in a `SqlEditor`, and can execute it through `queryCommands.executeQuery`.
//! The Rune port keeps the same two-step flow: presses emit [`ObjectAction`]s,
//! the host executes them and feeds [`ObjectEvent`]s back — no fake IPC.
//!
//! ## Local stand-ins (removal stage)
//!
//! The full `SqlEditor` engine is a separate port; this view renders the DDL as
//! a selectable keyed block (`db-object-ddl`). Remove when that editor is
//! composed here. The object identity fields mirror React's props because the
//! host has no panel/object-store slice yet; remove when that slice lands.
//!
//! ## Keys
//!
//! `db-object-view` (root), `-header`, `-title`, `-refresh`, `-execute`,
//! `-loading`, `-editor`, `-ddl`, `-message`.

use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use std::rc::Rc;

use rune::{row, text, El};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::icons::{ICON_PLAY, ICON_REFRESH};
use crate::ui::bind_action as emit;
use crate::ui::kit::kit;
use crate::ui::spinner::{Spinner, SpinnerSize};

/// React `DatabaseObjectKind` (from `@datazen/extension-points`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Function,
    Procedure,
    Trigger,
    Sequence,
    Type,
}

impl ObjectKind {
    /// React's kind label: three kinds are translated, the rest use the raw id.
    pub fn label(self) -> String {
        match self {
            Self::Function => t("objects.function").to_owned(),
            Self::Procedure => t("objects.procedure").to_owned(),
            Self::Trigger => t("objects.trigger").to_owned(),
            Self::Sequence => "sequence".to_owned(),
            Self::Type => "type".to_owned(),
        }
    }
}

/// The object identity the host supplies (React props).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectIdentity {
    pub db_session_id: String,
    pub database_type: Option<String>,
    pub database: String,
    pub kind: ObjectKind,
    pub name: String,
    pub object_schema: Option<String>,
    pub object_signature: Option<String>,
    pub object_target_schema: Option<String>,
    pub object_target_name: Option<String>,
}

/// The three `useState` values plus the loaded DDL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectViewState {
    pub ddl: String,
    pub loading: bool,
    pub running: bool,
    pub message: String,
}

/// Host calls the view emits. The host owns commands/session ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectAction {
    LoadDdl,
    Execute {
        sql: String,
        database: String,
        schema: Option<String>,
    },
}

/// Host answers fed back into the view state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectEvent {
    DdlLoaded(Result<String, String>),
    Executed(Result<(), String>),
}

impl ObjectViewState {
    /// React `loadDdl` prologue: clear the prior message and show the spinner.
    pub fn begin_load(&mut self) {
        self.loading = true;
        self.message.clear();
    }

    /// React's DDL answer: a failure is shown as a SQL comment, not an error bar.
    pub fn apply_ddl(&mut self, result: Result<String, String>) {
        self.loading = false;
        match result {
            Ok(text) => self.ddl = text,
            Err(error) => self.ddl = format!("-- {error}"),
        }
    }

    /// React `handleExecute` guard + payload readiness.
    pub fn begin_execute(&mut self) -> bool {
        if self.ddl.trim().is_empty() || self.loading || self.running {
            return false;
        }
        self.running = true;
        self.message.clear();
        true
    }

    /// React's execute answer: success shows the localized `objects.executeOk`.
    pub fn apply_execute(&mut self, result: Result<(), String>) {
        self.running = false;
        self.message = match result {
            Ok(()) => t("objects.executeOk").to_owned(),
            Err(error) => error,
        };
    }

    /// React `disabled={running || !ddl.trim() || loading}`.
    pub fn execute_disabled(&self) -> bool {
        self.running || self.ddl.trim().is_empty() || self.loading
    }
}

/// The snapshot a host supplies when an object is selected; carried by
/// `ContentViewVm` so `connection_page` can compose this view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseObjectVm {
    pub identity: ObjectIdentity,
    pub state: ObjectViewState,
}

type ActionFn<S> = Rc<dyn Fn(&mut S, ObjectAction) + 'static>;

/// Render the object detail view into `layer`.
pub fn build<S: 'static>(
    identity: &ObjectIdentity,
    state: &ObjectViewState,
    on_action: Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_view(identity, state, on_action, false, dark, layer)
}

pub(crate) fn build_read_only<S: 'static>(
    identity: &ObjectIdentity,
    state: &ObjectViewState,
    on_action: ActionFn<S>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_view(identity, state, Some(on_action), true, dark, layer);
}

fn build_view<S: 'static>(
    identity: &ObjectIdentity,
    state: &ObjectViewState,
    on_action: Option<ActionFn<S>>,
    read_only: bool,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let mut root = layout::full_column("db-object-view")
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .gap(0.0);

    // Header: `kindLabel · schema.name`, then refresh and run actions.
    let title = match &identity.object_schema {
        Some(schema) if !schema.is_empty() => {
            format!("{} · {}.{}", identity.kind.label(), schema, identity.name)
        }
        _ => format!("{} · {}", identity.kind.label(), identity.name),
    };
    let refresh = crate::ui::button::small("", ButtonVariant::Ghost)
        .icon(&ICON_REFRESH)
        .build_keyed(k, "db-object-refresh")
        .on_press(emit(&on_action, ObjectAction::LoadDdl));

    let execute = crate::ui::button::small(t("query.execute"), ButtonVariant::Contrast)
        .icon(&ICON_PLAY)
        .disabled(read_only || state.execute_disabled())
        .build_keyed(k, "db-object-execute")
        .on_press({
            let callback = on_action.clone();
            let sql = state.ddl.clone();
            let database = identity.database.clone();
            let schema = identity.object_schema.clone();
            move |s: &mut S| {
                if let Some(callback) = &callback {
                    callback(
                        s,
                        ObjectAction::Execute {
                            sql: sql.clone(),
                            database: database.clone(),
                            schema: schema.clone(),
                        },
                    );
                }
            }
        });
    root = root.child(
        layout::full_row("db-object-header")
            .h(36.0)
            .min_w(0.0)
            .center_y()
            .gap(8.0)
            .child(text(title).key("db-object-title").wrap())
            .child(row().flex_width())
            .child(refresh)
            .child(execute),
    );

    if state.loading {
        root = root.child(
            layout::full_row("db-object-loading")
                .flex_height()
                .center()
                .child(
                    Spinner::new("db-object-spinner")
                        .size(SpinnerSize::Lg)
                        .build(dark),
                ),
        );
    } else {
        // T322: the DDL text block is the real DDLView (read-only code block,
        // copy control and header). The `db-object-ddl` root key is preserved.
        let mut ddl_layer = Vec::new();
        crate::views::ddl_view::build_snapshot::<S>(
            &state.ddl,
            None::<std::rc::Rc<dyn Fn(&mut S, &mut rune::Tx)>>,
            dark,
            &mut ddl_layer,
        );
        let mut editor = layout::pane("db-object-editor").min_w(0.0);
        for element in ddl_layer {
            editor = editor.child(element);
        }
        root = root.child(editor);
    }
    if !state.message.is_empty() {
        root = root.child(
            layout::flexible_row("db-object-message").child(
                text(state.message.clone())
                    .key("db-object-message-text")
                    .fit_width()
                    .wrap_anywhere(),
            ),
        );
    }
    layer.push(root);
}
