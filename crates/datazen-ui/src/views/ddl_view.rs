//! DDL detail view, ported from
//! `packages/frontend/src/windows/connection/DDLView.tsx`.
//!
//! React loads a relation's DDL with `fetchRelationDdl`, shows a spinner while
//! loading, a `CopyableError` on failure, and a read-only `SqlCodeBlock` with a
//! copy button otherwise. The Rune port keeps that three-way split. Async work
//! is an injected [`DdlAction`] the host executes; copying uses the host copy
//! port (`Tx::copy`) with a real 2000ms feedback wake — no fake IPC, no threads.
//!
//! ## Local stand-ins (removal stage)
//!
//! `SqlCodeBlock` is a CodeMirror engine port with no Rune counterpart; the DDL
//! is rendered as a selectable keyed block. Remove when that engine lands.
//! `DIdentity` mirrors React props until the host panel store owns them.
//!
//! ## Keys
//!
//! `ddl-view` (root; `db-object-ddl` when composed into T305's editor slot),
//! `-loading`, `-loading-text`, `-error`, `-header`, `-title`, `-copy`,
//! `-code`, `-ddl`.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::KitText;
use std::rc::Rc;
use std::time::Duration;

use rune::{row, text, El, Tx};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::icons::{ICON_CHECK, ICON_COPY};
use crate::ui::copyable::CopyableError;
use crate::ui::kit::kit;
use crate::ui::spinner::{Spinner, SpinnerSize};

pub(crate) mod table;

/// React's copy feedback lifetime: `setTimeout(..., 2000)`.
const COPIED_MS: u64 = 2000;

/// The identity React passes to `fetchRelationDdl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DdlIdentity {
    pub table_name: String,
    pub database: String,
    pub database_type: Option<String>,
    pub is_view: bool,
}

/// The four `useState` values; `copied_until` is the host-owned deadline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DdlViewState {
    pub ddl: String,
    pub loading: bool,
    pub error: String,
    pub copied_until: Option<f64>,
}

/// Host calls the view emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DdlAction {
    Load,
    Copy,
}

impl DdlViewState {
    /// React's effect prologue: clear both prior values and start the spinner.
    pub fn begin_load(&mut self) {
        self.loading = true;
        self.error.clear();
        self.ddl.clear();
    }

    /// React's answer: `if (!result)` is false for any string, including an
    /// empty or whitespace-only one, so every `Some(text)` is the DDL. Only a
    /// missing result (`None`) or a rejection is a failure. Both clear the spinner.
    pub fn apply_load(&mut self, result: Result<Option<String>, String>) {
        self.loading = false;
        match result {
            Ok(Some(text)) => {
                self.ddl = text;
                self.error.clear();
            }
            Ok(_) => {
                self.ddl.clear();
                self.error = t("ddl.loadFailed").to_owned();
            }
            Err(message) => {
                self.ddl.clear();
                self.error = if message.is_empty() {
                    t("ddl.loadFailed").to_owned()
                } else {
                    message
                };
            }
        }
    }

    /// React `copied` is true for 2000ms after a successful copy.
    pub fn copied(&self, now: f64) -> bool {
        self.copied_until.is_some_and(|until| now < until)
    }
}

type ActionFn<S> = Rc<dyn Fn(&mut S, DdlAction) + 'static>;
type CopyFn<S> = Rc<dyn Fn(&mut S, &mut Tx) + 'static>;

/// Render the DDL view into `layer`. `root_key` is `ddl-view` for the standalone
/// view and `db-object-ddl` when composed into T305's editor slot.
pub fn build<S: 'static>(
    identity: &DdlIdentity,
    state: &DdlViewState,
    root_key: &str,
    now: f64,
    on_action: Option<ActionFn<S>>,
    on_copy: Option<CopyFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    if state.loading {
        layer.push(
            layout::full_row(format!("{root_key}-loading"))
                .flex_height()
                .center()
                .gap(8.0)
                .child(
                    Spinner::new(format!("{root_key}-spinner"))
                        .size(SpinnerSize::Lg)
                        .build(dark),
                )
                .child(
                    text(t("ddl.generating"))
                        .key(format!("{root_key}-loading-text"))
                        .wrap(),
                ),
        );
        return;
    }
    if !state.error.is_empty() {
        layer.push(
            layout::flexible_row(format!("{root_key}-error"))
                .center()
                .child(
                    CopyableError::new(format!("{root_key}-error-text"), state.error.clone())
                        .build::<S>(k),
                ),
        );
        return;
    }

    let copied = state.copied(now);
    let mut root = layout::full_column(root_key.to_owned())
        .h_full()
        .min_w(0.0)
        .min_h(0.0);

    let title = if identity.table_name.is_empty() {
        "DDL".to_owned()
    } else {
        format!("{} · DDL", identity.table_name)
    };
    let mut copy = button::small(
        if copied {
            t("common.copied")
        } else {
            t("common.copy")
        },
        ButtonVariant::Ghost,
    )
    .icon(if copied { &ICON_CHECK } else { &ICON_COPY })
    .build_keyed(k, format!("{root_key}-copy"));
    if !state.ddl.is_empty() {
        let ddl = state.ddl.clone();
        let on_action = on_action.clone();
        let on_copy = on_copy.clone();
        copy = copy.on_press_tx(move |s: &mut S, tx: &mut Tx| {
            tx.copy(ddl.clone());
            // Real timed wake for the 2000ms feedback revert.
            tx.wake_after(Duration::from_millis(COPIED_MS));
            if let Some(handler) = &on_copy {
                handler(s, tx);
            }
            if let Some(handler) = &on_action {
                handler(s, DdlAction::Copy);
            }
        });
    }
    root = root.child(
        layout::flexible_aligned_row(format!("{root_key}-header"), 8.0)
            .child(
                crate::ui::typography::secondary(k, title)
                    .key(format!("{root_key}-title"))
                    .wrap(),
            )
            .child(row().flex_width())
            .child(copy),
    );
    root = root.child(
        layout::pane(format!("{root_key}-code")).min_w(0.0).child(
            k.base_text(state.ddl.clone(), crate::sql_editor::editor_font())
                .key(format!("{root_key}-ddl"))
                .selectable(true)
                .fit_width()
                .wrap_anywhere(),
        ),
    );
    layer.push(root);
}

/// Snapshot entry point for T305's `db-object-ddl` block: its own state machine
/// already loaded the DDL, so only display/copy are wired here.
pub fn build_snapshot<S: 'static>(
    ddl: &str,
    on_copy: Option<CopyFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let identity = DdlIdentity {
        table_name: String::new(),
        database: String::new(),
        database_type: None,
        is_view: false,
    };
    let state = DdlViewState {
        ddl: ddl.to_owned(),
        ..Default::default()
    };
    build::<S>(
        &identity,
        &state,
        "db-object-ddl",
        0.0,
        None,
        on_copy,
        dark,
        layer,
    );
}
