//! The 48pt content toolbar — 1:1 port of React `ContentToolbar.tsx`.
//!
//! The React component is controlled entirely by props; this module keeps that
//! seam with [`ContentToolbarVm`] and host callbacks instead of reaching into
//! `AppState`. `views::chrome::content_toolbar` builds the VM from the current
//! section and wires the actions the Rune host already has; a view track can
//! enable the remaining flags without touching this component.
//!
//! React `data-testid` values are kept as element keys:
//! `conn-toolbar-new-query`, `content-toolbar-new-table`,
//! `content-toolbar-er-diagram`, `content-toolbar-objects`,
//! `content-toolbar-privileges`, `conn-toolbar-export`, `conn-toolbar-ai`,
//! `conn-toolbar-kv-context-bar`. The pre-existing `toolbar-new-query` key is
//! kept as a zero-size marker so older probes still find the new-query action.
//!
//! `compact` is supplied by the VM or computed from the measured catalog toolbar.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::tok::{self, type_};

use crate::icons::{
    ICON_CONNECTIONS, ICON_DOWNLOAD, ICON_PANEL_LEFT_CLOSE, ICON_PANEL_LEFT_OPEN,
    ICON_PANEL_RIGHT_CLOSE, ICON_PANEL_RIGHT_OPEN, ICON_PLUS, ICON_SETTINGS, ICON_SPARKLES,
    ICON_TABLE, ICON_TERMINAL,
};

/// React `ToolbarShell` band height (`h-12 min-h-[48px]`).
pub const TOOLBAR_HEIGHT: f32 = 48.0;

/// React `useCompactToolbar` constants.
pub const TOOLBAR_EXPANDED_BUTTON_WIDTH: f32 = 96.0;
pub const TOOLBAR_GAP: f32 = 8.0;
pub const TOOLBAR_HORIZONTAL_PADDING: f32 = 32.0;

/// React `estimateExpandedToolbarWidth`.
pub fn estimate_expanded_toolbar_width(
    expanded_button_count: usize,
    fixed_extra_width: f32,
) -> f32 {
    let count = expanded_button_count;
    TOOLBAR_HORIZONTAL_PADDING
        + count as f32 * TOOLBAR_EXPANDED_BUTTON_WIDTH
        + count.saturating_sub(1) as f32 * TOOLBAR_GAP
        + fixed_extra_width
}

/// React `contentToolbarExpandedMinWidth` — the exact left-button arithmetic.
pub fn content_toolbar_expanded_min_width(vm: &ContentToolbarVm) -> f32 {
    // The width estimate budgets two buttons for object browsing and privileges.
    let left_buttons = usize::from(vm.show_new_query)
        + usize::from(vm.show_new_table)
        + usize::from(vm.show_er_diagram)
        + 2 * usize::from(vm.show_objects)
        + usize::from(vm.can_export());
    let right_cluster = 120.0;
    let detail_toggle = if vm.detail_panel_applicable {
        36.0
    } else {
        0.0
    };
    estimate_expanded_toolbar_width(left_buttons, TOOLBAR_GAP + right_cluster + detail_toggle)
}

/// The state relay of an active KV panel. Only the selected key matters: an
/// absent or blank key means the AI button must not be offered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KvPanelState {
    pub selected_key: Option<String>,
}

impl KvPanelState {
    /// React `hasKvAiFacts({ selectedKey })` — a blank key is no fact.
    pub fn has_ai_facts(&self) -> bool {
        self.selected_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
    }
}

/// React `ContentToolbarProps` as a cloneable value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentToolbarVm {
    pub show_new_query: bool,
    pub show_new_table: bool,
    pub show_er_diagram: bool,
    pub show_objects: bool,
    pub show_batch_export: bool,
    pub ai_chat_open: bool,
    pub detail_panel_applicable: bool,
    pub detail_open: bool,
    /// A driver contributed a context bar (`contextBarSlot` present).
    pub has_context_bar: bool,
    /// `undefined` on a relational panel; present on a KV panel.
    pub kv_panel: Option<KvPanelState>,
    /// `useCompactToolbar` hides labels in narrow bands.
    pub compact: bool,
    pub catalog_view_dark: Option<bool>,
    /// Resolved `t("common.newQuery")` strings. The T0-03 sweep pins two calls
    /// to that key in `views/chrome.rs`, so the host supplies both the visible
    /// label and the accessible label instead of the builder calling `t`.
    pub new_query_label: String,
    pub new_query_aria: String,
    /// Section title shown at the left edge (existing `content-toolbar-title`).
    pub title: String,
    /// The host chooses which right-side actions are available.
    pub show_docs: bool,
    pub show_ai: bool,
}

impl ContentToolbarVm {
    fn can_export(&self) -> bool {
        self.show_batch_export && self.show_new_query
    }

    /// React `showAiChat`: no relay (relational) or a KV panel with a key.
    pub fn show_ai_chat(&self) -> bool {
        self.kv_panel
            .as_ref()
            .map_or(true, KvPanelState::has_ai_facts)
    }
}

type ActionTx<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

pub struct ContentToolbar<'a, S: 'static> {
    vm: &'a ContentToolbarVm,
    callbacks: Callbacks<S>,
    on_batch_export: Option<ActionTx<S>>,
    detail_tx: Option<ActionTx<S>>,
}

crate::ui::callback_group! {
    Callbacks<S> for ContentToolbar<'_, S> {
        on_new_query(&mut S);
        on_create_table(&mut S);
        on_er_diagram(&mut S);
        on_objects(&mut S);
        on_privileges(&mut S);
        on_docs(&mut S);
        on_ai_chat(&mut S);
        on_detail(&mut S);
    }
}

impl<'a, S: 'static> ContentToolbar<'a, S> {
    pub fn new(vm: &'a ContentToolbarVm) -> Self {
        Self {
            vm,
            callbacks: Callbacks::default(),
            on_batch_export: None,
            detail_tx: None,
        }
    }

    crate::ui::tx_callbacks! {
        on_batch_export() pub(crate) on_batch_export_tx;
    }

    pub(crate) fn on_detail_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.detail_tx = Some(Rc::new(f));
        self
    }

    pub fn build(self, theme: tok::Theme) -> El {
        let vm = self.vm;
        let palette = vm.catalog_view_dark.map(crate::ui::theme::colors);
        let compact = if palette.is_some() {
            rune::memo::layout_size("content-toolbar")
                .is_none_or(|[width, _]| width < content_toolbar_expanded_min_width(vm))
        } else {
            vm.compact
        };
        let primary = palette.map(|p| ButtonPaint {
            background: p.accent,
            hover: p.accent_hover,
            hover_border: p.accent_hover,
            foreground: p.on_accent,
            border: p.accent,
        });
        let secondary = palette.map(|p| ButtonPaint {
            background: p.surface_alt,
            hover: p.surface_raised,
            hover_border: p.edge_hi,
            foreground: p.fg,
            border: p.edge,
        });
        let mut bar = row()
            .key("content-toolbar")
            .role("toolbar")
            .w_full()
            .h(TOOLBAR_HEIGHT)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(palette.map_or(theme.bg, |p| p.surface_alt));
        if let Some(palette) = palette {
            bar = bar.border_sides([0.0, 0.0, 1.0, 0.0], palette.edge);
        }

        bar.push_if(!vm.title.is_empty(), || {
            crate::ui::typography::secondary_label(theme, &vm.title).key("content-toolbar-title")
        });

        bar.push_if(vm.has_context_bar, || {
            row()
                .key("conn-toolbar-kv-context-bar")
                .label("kv-context-bar")
                .flex_width()
                .h(TOOLBAR_HEIGHT)
        });

        let callbacks = self.callbacks;
        bar.push_if(vm.show_new_query, || {
            button(
                &theme,
                "conn-toolbar-new-query",
                &vm.new_query_label,
                &vm.new_query_aria,
                &ICON_PLUS,
                compact,
                false,
                primary,
            )
            .child(
                col()
                    .key("toolbar-new-query")
                    .size(0.0, 0.0)
                    .absolute(0.0, 0.0)
                    .a11y_hidden(),
            )
            .on_optional_press(&callbacks.on_new_query)
        });

        let command = |key: &str, title: &str, glyph| {
            let label = t(title);
            button(&theme, key, label, label, glyph, compact, false, secondary)
        };
        bar.push_if(vm.show_new_table, || {
            command("content-toolbar-new-table", "common.newTable", &ICON_TABLE)
                .on_optional_press(&callbacks.on_create_table)
        });
        bar.push_if(vm.show_er_diagram, || {
            // Keep the separate wrapper and activation keys for keyboard and e2e queries.
            let diagram = command(
                "content-toolbar-er-diagram-button",
                "common.erDiagram",
                &crate::icons::ICON_GIT_FORK,
            )
            .on_optional_press(&callbacks.on_er_diagram);
            row().key("content-toolbar-er-diagram").child(diagram)
        });
        bar.push_if(vm.show_objects, || {
            command(
                "content-toolbar-objects",
                "objects.title",
                &ICON_CONNECTIONS,
            )
            .on_optional_press(&callbacks.on_objects)
        });
        bar.push_if(callbacks.on_privileges.is_some(), || {
            command(
                "content-toolbar-privileges",
                "privileges.title",
                &ICON_SETTINGS,
            )
            .on_optional_press(&callbacks.on_privileges)
        });
        bar.push_if(vm.can_export(), || {
            const KEY: &str = "conn-toolbar-export";
            let export = command(KEY, "batchExport.title", &ICON_DOWNLOAD);
            match self.on_batch_export {
                Some(action) => {
                    crate::ui::dialog::on_activate(export, KEY.into(), move |state, tx| {
                        action(state, tx)
                    })
                }
                None => export,
            }
        });

        bar.push_if(!vm.has_context_bar, || row().flex_width());

        // Trailing controls always show icons, including on wide screens.
        let trailing = |key: &str, title: &str, glyph, active| {
            button(&theme, key, title, title, glyph, true, active, None)
        };
        bar.push_if(vm.show_docs, || {
            trailing(
                "content-toolbar-docs",
                t("docs.openAiHelp"),
                &ICON_TERMINAL,
                false,
            )
            .on_optional_press(&callbacks.on_docs)
        });
        bar.push_if(vm.show_ai && vm.show_ai_chat(), || {
            let title = if vm.kv_panel.is_some() {
                t("redis.ai.context.tooltip")
            } else {
                "AI"
            };
            trailing("conn-toolbar-ai", title, &ICON_SPARKLES, vm.ai_chat_open)
                .on_optional_press(&callbacks.on_ai_chat)
        });
        bar.push_if(vm.detail_panel_applicable, || {
            let title = t(if vm.detail_open {
                "detail.hide"
            } else {
                "detail.show"
            });
            let glyph = match (self.detail_tx.is_some(), vm.detail_open) {
                (true, true) => &ICON_PANEL_RIGHT_CLOSE,
                (true, false) => &ICON_PANEL_RIGHT_OPEN,
                (false, true) => &ICON_PANEL_LEFT_CLOSE,
                (false, false) => &ICON_PANEL_LEFT_OPEN,
            };
            let toggle = trailing(
                "content-toolbar-detail-toggle",
                title,
                glyph,
                vm.detail_open,
            )
            .on_optional_press(&callbacks.on_detail);
            match self.detail_tx {
                Some(action) => {
                    toggle.on_press(move |state: &mut S, tx: &mut rune::Tx| action(state, tx))
                }
                None => toggle,
            }
        });
        bar
    }
}

#[derive(Clone, Copy)]
struct ButtonPaint {
    background: rune::Color,
    hover: rune::Color,
    hover_border: rune::Color,
    foreground: rune::Color,
    border: rune::Color,
}

fn button(
    theme: &tok::Theme,
    key: &str,
    label: &str,
    aria: &str,
    glyph: &'static rune::Icon,
    compact: bool,
    active: bool,
    paint: Option<ButtonPaint>,
) -> El {
    let mut el = crate::ui::button::action(key, aria)
        .h(32.0)
        .px(if paint.is_some() && compact {
            6.0
        } else {
            10.0
        })
        .gap(6.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if active {
            theme.control_off
        } else {
            rune::Color::TRANSPARENT
        })
        .child(
            icon(glyph, 14.0)
                .color(paint.map_or(theme.text_secondary, |p| p.foreground))
                .a11y_hidden(),
        );
    if let Some(paint) = paint {
        el = el.fill(paint.background).border(1.0, paint.border);
        if !active {
            el = el.hover(paint.hover).hover_border(paint.hover_border);
        }
    } else if !active {
        el = el.hover(theme.hover);
    }
    el.push_if(!compact, || {
        styled_text(
            label,
            type_::LABEL,
            paint.map_or(theme.text, |p| p.foreground),
        )
    });
    el
}
