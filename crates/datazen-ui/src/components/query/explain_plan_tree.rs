
use crate::ui::prelude::*;
use std::{collections::HashSet, rc::Rc};

use rune::{el, Color, Key, KeyEvent, ScrollSpec};

use crate::icons::{ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT};
use crate::ui::palette::code_palette;

pub type ExpandOverrides = HashSet<String>;

pub use datazen_ui_api::{ExplainPlanDetail, ExplainPlanNode};

pub fn default_expanded(depth: u32) -> bool {
    depth < 2
}

pub fn is_node_expanded(overrides: &ExpandOverrides, id: &str, depth: u32) -> bool {
    default_expanded(depth) ^ overrides.contains(id)
}

pub fn toggle_node(overrides: &mut ExpandOverrides, id: impl Into<String>) {
    let id = id.into();
    if !overrides.remove(&id) {
        overrides.insert(id);
    }
}

type ToggleFn<S> = Rc<dyn Fn(&mut S, String)>;

pub struct ExplainPlanTree<'plan, S: 'static> {
    key: String,
    plan_tree: Option<&'plan ExplainPlanNode>,
    read_overrides: fn(&S) -> &ExpandOverrides,
    toggle: ToggleFn<S>,
    scroll_in_parent: bool,
}

impl<'plan, S: 'static> ExplainPlanTree<'plan, S> {
    pub fn new(
        plan_tree: Option<&'plan ExplainPlanNode>,
        read_overrides: fn(&S) -> &ExpandOverrides,
        toggle: impl Fn(&mut S, String) + 'static,
    ) -> Self {
        Self {
            key: "explain-plan-tree".to_string(),
            plan_tree,
            read_overrides,
            toggle: Rc::new(toggle),
            scroll_in_parent: false,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
    }

    pub(crate) fn scroll_in_parent(mut self) -> Self {
        self.scroll_in_parent = true;
        self
    }

    pub fn build(self, s: &S, dark: bool) -> El {
        let Some(root) = self.plan_tree else {
            return el();
        };
        let k = kit(dark);
        let overrides = (self.read_overrides)(s);
        let purple = code_palette(dark).keyword;
        let ctx = RenderCtx {
            k,
            prefix: &self.key,
            overrides,
            toggle: self.toggle,
            purple,
            purple_fill: purple.alpha(0.10),
            badge_font: TextStyle {
                size: 10.0,
                line_height: 13.0,
                ..k.ty.text_xsmall
            },
            detail_font: TextStyle {
                size: 10.0,
                line_height: 13.0,
                ..k.ty.text_xsmall
            },
        };

        let title = text(t("explain.planTree"))
            .key(format!("{}-title", self.key))
            .font(TextStyle {
                tracking: 0.6,
                ..k.ty.small_medium
            })
            .color(k.c.text_muted);

        let rows = col()
            .fit_width()
            .padding(8.0)
            .framed(k, k.radius.sm, k.c.layer_01)
            .child(render_node(root, 0, &ctx));
        let rows = if self.scroll_in_parent {
            rows.key(format!("{}-rows", self.key))
        } else {
            rows.key(format!("{}-scroll", self.key))
                .max_h(280.0)
                .scroll(ScrollSpec::default())
        };

        layout::stack(self.key, 6.0).child(title).child(rows)
    }
}

struct RenderCtx<'a, S: 'static> {
    k: &'a Kit,
    prefix: &'a str,
    overrides: &'a ExpandOverrides,
    toggle: ToggleFn<S>,
    purple: Color,
    purple_fill: Color,
    badge_font: TextStyle,
    detail_font: TextStyle,
}

fn render_node<S: 'static>(node: &ExplainPlanNode, depth: u32, ctx: &RenderCtx<'_, S>) -> El {
    let base = format!("{}-node-{}", ctx.prefix, node.id);
    let has_children = !node.children.is_empty();
    let expanded = has_children && is_node_expanded(ctx.overrides, &node.id, depth);
    let k = ctx.k;

    let chevron = if has_children {
        let (glyph, glyph_key) = if expanded {
            (&ICON_CHEVRON_DOWN, format!("{base}-glyph-down"))
        } else {
            (&ICON_CHEVRON_RIGHT, format!("{base}-glyph-right"))
        };
        el().key(format!("{base}-chevron"))
            .size(12.0, 12.0)
            .shrink()
            .child(icon(glyph, 12.0).key(glyph_key).color(k.c.icon_muted))
    } else {
        el().key(format!("{base}-chevron"))
            .size(12.0, 12.0)
            .shrink()
    };

    let mut header = layout::full_row(format!("{base}-header"))
        .flex_wrap()
        .items_center()
        .gap(6.0)
        .child(
            crate::ui::typography::strong_caption(k, node.label.clone())
                .key(format!("{base}-label"))
                .shrink(),
        );
    header.push_some(node.cost, |cost| {
        k.accent_text(format!("cost {cost:.2}"), ctx.badge_font)
            .key(format!("{base}-cost"))
            .fill(k.alpha(k.c.bg_accent, 0.10))
            .radius(4.0)
            .px(6.0)
            .py(2.0)
    });
    header.push_some(node.rows, |rows| {
        styled_text(format!("rows {rows}"), ctx.badge_font, ctx.purple)
            .key(format!("{base}-rows"))
            .fill(ctx.purple_fill)
            .radius(4.0)
            .px(6.0)
            .py(2.0)
    });

    let mut body = layout::split_column(format!("{base}-body"))
        .gap(2.0)
        .child(header);
    if !node.details.is_empty() {
        let mut details = layout::flexible_column(format!("{base}-details"))
            .mt(2.0)
            .gap(2.0);
        for (i, detail) in node.details.iter().take(6).enumerate() {
            let line = layout::full_row(format!("{base}-detail-{i}"))
                .items_start()
                .gap(4.0)
                .child(
                    k.muted_text(format!("{}: ", detail.key), ctx.detail_font)
                        .key(format!("{base}-detail-{i}-key"))
                        .shrink(),
                )
                .child(
                    k.faint_text(detail.value.clone(), ctx.detail_font)
                        .key(format!("{base}-detail-{i}-value"))
                        .wrap()
                        .flex_width(),
                );
            details = details.child(line);
        }
        body = body.child(details);
    }

    let mut row_el = layout::full_row(format!("{base}-row"))
        .items_start()
        .gap(4.0)
        .pl(depth as f32 * 12.0)
        .pr(4.0)
        .py(2.0)
        .radius(k.radius.sm)
        .child(chevron)
        .child(body);
    if has_children {
        let id = node.id.clone();
        let toggle = Rc::clone(&ctx.toggle);
        row_el = row_el
            .focusable(true)
            .hover(k.c.hover)
            .expanded(expanded)
            .on_press(move |s: &mut S| toggle(s, id.clone()));
        let id = node.id.clone();
        let toggle = Rc::clone(&ctx.toggle);
        row_el = row_el.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut rune::Tx| {
            if matches!(ev.key, Key::Enter) {
                toggle(s, id.clone());
                true
            } else {
                false
            }
        });
    }

    let mut wrapper = layout::full_column(base.clone()).child(row_el);
    if expanded {
        let mut children = layout::full_column(format!("{base}-children"));
        for child in &node.children {
            children = children.child(render_node(child, depth + 1, ctx));
        }
        wrapper = wrapper.child(children);
    }
    wrapper
}
