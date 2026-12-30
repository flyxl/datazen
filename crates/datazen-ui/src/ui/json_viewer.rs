//! The JSON viewer: one raw text source rendered as tree/raw/pretty/minify.
//!
//! This reusable viewer is ported from `packages/ui/src/JsonViewer.tsx` and powers
//! the table's Quick Look for structured values.
//!
//! ## What it owns
//!
//! - Four views from the same original text: `tree` (collapsible, read-only),
//!   `raw` (exact original), `pretty` (two-space indent), and `minify` (single line).
//! - A mode bar with focusable mode buttons and an optional `on_mode` callback.
//! - Parse-on-build via `serde_json::Value`. When unparseable (including empty or
//!   whitespace-only input), modes collapse to `raw` only, a parse-error bar is shown,
//!   and the original text remains visible as raw content (never hidden).
//! - Default-open depth (default 2): nodes at depth `< open_depth` start expanded.
//!   Collapsed branch children are not generated at all, so large documents only
//!   render opened nodes.
//! - Text/tree content bodies are clamped in height (`max_h(360.0)`) and scroll internally.
//!
//! Everything visual comes from [`Kit`] (`c.*`, `k.ty.*`, `k.radius.*`); no
//! colour literals live here.
//!
//! ## What it leaves out
//!
//! - Persistence of mode/toggle state. The caller owns state and rebuilds the
//!   view: pass `mode(...)`, `toggled(...)` (paths whose open state differs from
//!   the default), `on_mode(...)`, and `on_toggle(...)`.
//! - Editing, selection/copy affordances beyond selectable text, and keyboard
//!   navigation inside the tree (arrow-key traversal) — recorded as follow-up
//!   gaps; mode buttons are focusable and activatable.
//!
//! ## Key convention and React mapping
//!
//! Caller passes a prefix key (e.g. `jv`). Suffixes align with React testids where
//! applicable; tree node/toggle keys remain path-based (Rune-specific) for stable
//! element-level assertions.
//!
//! | React testid/suffix      | Rune key                | Notes |
//! |--------------------------|-------------------------|-------|
//! | `<key>`                  | `<key>`                 | Equivalent root container |
//! | `<key>-mode-bar`         | `<key>-mode-bar`        | Equivalent mode bar |
//! | `<key>-mode-{id}`        | `<key>-mode-{id}`       | Equivalent mode button (`tree/raw/pretty/minify`) |
//! | `<key>-parse-error`      | `<key>-parse-error`     | Equivalent parse error badge/bar; shown when unparseable |
//! | `<key>-text`            | `<key>-text`            | Equivalent text content container (raw/pretty/minify, incl. unparseable raw) |
//! | `<key>-tree`             | `<key>-tree`            | Equivalent tree container (valid JSON, tree mode) |
//! | *(none in React)*        | `<key>-node-{path}`     | Rune-specific: path-keyed tree node (`root`, `.key`, `[i]`) for assertions |
//! | *(none in React)*        | `<key>-toggle-{path}`   | Rune-specific: path-keyed expand/collapse control |
//! | *(none in React)*        | `<key>-slot-*-{open\|closed}` | Rune-internal reconciliation slot, not part of React contract |
//!
//! `path` is `root` for the document root, then `.<name>` for object members and
//! `[i]` for array items (for example `root.a[0]`).

use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use std::{collections::BTreeSet, rc::Rc};

use rune::{col, row, text, El};
use rune_kit::Kit;
use serde_json::Value;

use crate::i18n;

/// Display mode for a JSON document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum JsonDisplayMode {
    #[default]
    Tree,
    Raw,
    Pretty,
    Minify,
}

impl JsonDisplayMode {
    crate::ui::choice_labels! {
        fn id;
        fn label;
        {
            Tree => ("tree", "Tree"),
            Raw => ("raw", "Raw"),
            Pretty => ("pretty", "Pretty"),
            Minify => ("minify", "Minify"),
        }
        const ALL: [JsonDisplayMode; 4];
    }
}

/// Default number of levels opened in tree mode.
pub const DEFAULT_OPEN_DEPTH: usize = 2;

type ModeBind = Box<dyn Fn(El, JsonDisplayMode) -> El>;
type ToggleBind = Box<dyn Fn(El, String) -> El>;

/// A read-only JSON viewer with tree/raw/pretty/minify modes.
pub struct JsonViewer {
    key: String,
    text: String,
    mode: JsonDisplayMode,
    open_depth: usize,
    toggled: BTreeSet<String>,
    grow: bool,
    height: Option<f32>,
    on_mode: Option<ModeBind>,
    on_toggle: Option<ToggleBind>,
    validated_value: Option<Rc<Value>>,
}

impl JsonViewer {
    pub fn new(key: impl Into<String>, text: &str) -> Self {
        Self {
            key: key.into(),
            text: text.to_owned(),
            mode: JsonDisplayMode::Tree,
            open_depth: DEFAULT_OPEN_DEPTH,
            toggled: BTreeSet::new(),
            grow: false,
            height: None,
            on_mode: None,
            on_toggle: None,
            validated_value: None,
        }
    }

    crate::ui::setters! {
        pub mode: JsonDisplayMode;
        pub open_depth: usize;
    }

    /// Paths whose open state is flipped from the default (`depth < open_depth`).
    pub fn toggled<I, P>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<String>,
    {
        self.toggled = paths.into_iter().map(Into::into).collect();
        self
    }

    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    crate::ui::setters! {
        pub height: f32 => Some;
    }

    /// Called when a mode button is pressed.
    pub fn on_mode<S: 'static>(
        mut self,
        f: impl Fn(&mut S, JsonDisplayMode) + Clone + 'static,
    ) -> Self {
        self.on_mode = Some(Box::new(move |el, mode| {
            let f = f.clone();
            el.on_press(move |s: &mut S| f(s, mode))
        }));
        self
    }

    /// Called when a tree node toggle is pressed, with the node path.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S, String) + Clone + 'static) -> Self {
        self.on_toggle = Some(Box::new(move |el, path| {
            let f = f.clone();
            el.on_press(move |s: &mut S| f(s, path.clone()))
        }));
        self
    }

    // This consumer supplies a validated projection and uses collision-free
    // opaque tree keys without the built-in selection-copy path.
    pub(crate) fn restricted_read_only(mut self, validated: Rc<Value>) -> Self {
        self.validated_value = Some(validated);
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let parsed = match &self.validated_value {
            Some(value) => Ok(Rc::clone(value)),
            None => serde_json::from_str::<Value>(&self.text).map(Rc::new),
        };
        let (value, parse_error) = match parsed {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e.to_string())),
        };

        let available_modes: Vec<JsonDisplayMode> = if parse_error.is_some() {
            vec![JsonDisplayMode::Raw]
        } else {
            JsonDisplayMode::ALL.to_vec()
        };
        let active_mode = if available_modes.contains(&self.mode) {
            self.mode
        } else {
            JsonDisplayMode::Raw
        };

        let modes_bar = self.build_modes_bar(k, &available_modes, active_mode);
        let mut root = layout::stack(self.key.clone(), 8.0).child(modes_bar);
        if self.grow {
            root = root.grow(1.0).min_h(0.0);
        }
        if let Some(h) = self.height {
            root = root.h(h);
        }

        if let Some(err) = parse_error {
            // Unparseable (including empty/whitespace-only): restrict to raw mode,
            // show parse error, and keep original text visible as raw content.
            let invalid = typography::warning_caption(
                k,
                format!("{} · {err}", i18n::t("jsonViewer.invalid")),
            )
            .key(format!("{}-parse-error", self.key))
            .wrap_anywhere();
            let body = self.build_text_body(k, &self.text);
            return root.child(invalid).child(body);
        }

        if let Some(val) = value {
            let body = match active_mode {
                JsonDisplayMode::Tree => self.build_tree_body(k, &val),
                JsonDisplayMode::Raw => self.build_text_body(k, &self.text),
                JsonDisplayMode::Pretty => {
                    let pretty = pretty_json(&val);
                    self.build_text_body(k, &pretty)
                }
                JsonDisplayMode::Minify => {
                    let min =
                        serde_json::to_string(val.as_ref()).unwrap_or_else(|_| self.text.clone());
                    self.build_text_body(k, &min)
                }
            };
            root = root.child(body);
        }

        root
    }

    fn build_modes_bar(&self, k: &Kit, modes: &[JsonDisplayMode], active: JsonDisplayMode) -> El {
        let mut bar = row()
            .key(format!("{}-mode-bar", self.key))
            .gap(2.0)
            .padding(2.0)
            .self_start()
            .outlined(k, k.radius.md)
            .items_start();
        for mode in modes {
            let selected = *mode == active;
            let mut btn =
                crate::ui::button::action(format!("{}-mode-{}", self.key, mode.id()), mode.label())
                    .px(8.0)
                    .py(2.0)
                    .radius(k.radius.sm)
                    .child(
                        text(mode.label())
                            .font(k.ty.text_xsmall)
                            .color(if selected {
                                k.c.text_accent
                            } else {
                                k.c.text_muted
                            }),
                    );
            if selected {
                btn = btn.fill(k.alpha(k.c.bg_accent, 0.15));
            } else {
                btn = btn.hover(k.c.hover);
            }
            if let Some(bind) = &self.on_mode {
                btn = bind(btn, *mode);
            }
            bar = bar.child(btn);
        }
        bar
    }

    fn scroll_body(&self, k: &Kit, suffix: &str) -> El {
        let body = layout::full_column(format!("{}-{suffix}", self.key))
            .min_h(0.0)
            .max_h(360.0)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .framed(k, k.radius.md, k.c.layer_01)
            .padding(8.0);
        if self.grow || self.height.is_some() {
            body.grow(1.0)
        } else {
            body
        }
    }

    fn build_text_body(&self, k: &Kit, content: &str) -> El {
        self.scroll_body(k, "text").child(
            typography::code(k, content.to_owned())
                .selectable(self.validated_value.is_none())
                .wrap_anywhere(),
        )
    }

    fn build_tree_body(&self, k: &Kit, value: &Value) -> El {
        let nodes = self.build_tree_node(k, "root", None, value, 0);
        self.scroll_body(k, "tree")
            .child(col().w_full().gap(2.0).child(nodes))
    }

    fn is_expanded(&self, path: &str, depth: usize) -> bool {
        let default_open = depth < self.open_depth;
        if self.toggled.contains(path) {
            !default_open
        } else {
            default_open
        }
    }

    fn build_tree_node(
        &self,
        k: &Kit,
        path: &str,
        name: Option<&str>,
        value: &Value,
        depth: usize,
    ) -> El {
        let is_branch = matches!(value, Value::Array(_) | Value::Object(_));
        let expanded = is_branch && self.is_expanded(path, depth);

        let mut head = row().w_full().items_start().gap(4.0);
        if is_branch {
            let marker = if expanded { "▾" } else { "▸" };
            let mut toggle = crate::ui::button::action(
                format!("{}-toggle-{}", self.key, path),
                if expanded { "Collapse" } else { "Expand" },
            )
            .px(2.0)
            .child(typography::caption(k, marker));
            if let Some(bind) = &self.on_toggle {
                toggle = bind(toggle, path.to_owned());
            }
            head = head.child(toggle);
        } else {
            head = head.child(typography::caption(k, "·").px(2.0));
        }

        if let Some(n) = name {
            head = head.child(typography::code(k, format!("{n}:")));
        }

        if is_branch {
            let (open_ch, close_ch) = if value.is_array() {
                ("[…]", "[ ]")
            } else {
                ("{…}", "{ }")
            };
            let summary = child_summary(value);
            let preview = if expanded { close_ch } else { open_ch };
            head = head.child(typography::muted_code(k, preview));
            if let Some(s) = summary {
                head = head.child(typography::caption(k, s));
            }
        } else {
            head = head.child(scalar_text(k, value));
        }

        let mut node = layout::stack(format!("{}-node-{}", self.key, path), 2.0).child(head);

        if expanded {
            let mut children = col().w_full().gap(2.0).pl(16.0);
            children = match value {
                Value::Array(items) => {
                    let mut c = children;
                    for (i, item) in items.iter().enumerate() {
                        let child_path = format!("{path}[{i}]");
                        c = c.child(self.build_tree_node(
                            k,
                            &child_path,
                            Some(&i.to_string()),
                            item,
                            depth + 1,
                        ));
                    }
                    c
                }
                Value::Object(map) => {
                    let mut c = children;
                    for (kname, item) in map.iter() {
                        let child_path = if self.validated_value.is_some() {
                            // Distinguish literal dotted/bracket/slash names from nested paths.
                            let component: String = kname
                                .as_bytes()
                                .iter()
                                .map(|byte| format!("{byte:02x}"))
                                .collect();
                            format!("{path}.~{component}")
                        } else {
                            format!("{path}.{kname}")
                        };
                        c = c.child(self.build_tree_node(
                            k,
                            &child_path,
                            Some(kname),
                            item,
                            depth + 1,
                        ));
                    }
                    c
                }
                _ => children,
            };
            node = node.child(children.key(format!("{}-slot-{}-open", self.key, path)));
        } else {
            // Keep a stable empty slot when collapsed so reconciliation drops the open subtree.
            node = node.child(col().key(format!("{}-slot-{}-closed", self.key, path)));
        }

        node
    }
}

fn child_summary(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => {
            let n = items.len();
            Some(if n == 1 {
                "1 item".to_owned()
            } else {
                format!("{n} items")
            })
        }
        Value::Object(map) => {
            let n = map.len();
            Some(if n == 1 {
                "1 key".to_owned()
            } else {
                format!("{n} keys")
            })
        }
        _ => None,
    }
}

fn scalar_text(k: &Kit, value: &Value) -> El {
    match value {
        Value::Null => typography::muted_code(k, "null"),
        Value::Bool(b) => k.accent_text(b.to_string(), k.ty.mono),
        Value::Number(n) => typography::code(k, n.to_string()),
        Value::String(s) => k.success_text(format!("\"{s}\""), k.ty.mono),
        _ => typography::code(k, value.to_string()),
    }
}

fn pretty_json(value: &Value) -> String {
    let mut out = String::new();
    write_pretty(value, 0, &mut out);
    out
}

fn write_pretty(value: &Value, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let child_indent = "  ".repeat(depth + 1);
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&child_indent);
                write_pretty(item, depth + 1, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&indent);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let len = map.len();
            for (i, (key, item)) in map.iter().enumerate() {
                out.push_str(&child_indent);
                out.push_str(&escape_json_string(key));
                out.push_str(": ");
                write_pretty(item, depth + 1, out);
                if i + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&indent);
            out.push('}');
        }
        _ => out.push_str(&value.to_string()),
    }
}

fn escape_json_string(s: &str) -> String {
    // serde_json::to_string produces a properly escaped JSON string literal.
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace('"', "\\\"")))
}
