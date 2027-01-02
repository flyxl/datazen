
use crate::components::sql_code_block::read_only_sql_code_block;
use crate::ui::prelude::*;
use rune::{Color, LoopSpec};

use super::ai_code_block_state::{
    apply_dialect_choice, display_label, is_sql_code_block, run_language, AiCodeBlockProps,
    AiCodeBlockState, CloseDialectFn, CopyPressedFn, ReadCodeBlockStateFn, SetDialectFn,
    SqlDialect, ToggleDialectOpenFn, ToggleFullscreenFn,
};
use crate::icons::{
    ICON_CHECK, ICON_CODE, ICON_COPY, ICON_MAXIMIZE_2, ICON_MINIMIZE_2, ICON_PLAY, ICON_PLUS,
};
use crate::ui::select::Select;
use std::rc::Rc;

pub type InsertSqlFn<S> = Rc<dyn Fn(&mut S, String)>;

pub type RunCodeFn<S> = Rc<dyn Fn(&mut S, String, String)>;

pub type NewQueryFn<S> = Rc<dyn Fn(&mut S, String)>;

pub type CopyCodeFn<S> = Rc<dyn Fn(&mut S, String, u64)>;

pub struct AiCodeBlock<S: 'static> {
    key: String,
    props: AiCodeBlockProps,
    read_state: ReadCodeBlockStateFn<S>,
    toggle_fullscreen: ToggleFullscreenFn<S>,
    set_dialect: SetDialectFn<S>,
    toggle_dialect_open: ToggleDialectOpenFn<S>,
    close_dialect: CloseDialectFn<S>,
    copy_pressed: CopyPressedFn<S>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiCodeBlock<S> {
        on_insert_sql(&mut S, String);
        on_run_code(&mut S, String, String);
        on_new_query(&mut S, String);
        on_copy(&mut S, String, u64);
    }
}

impl<S: 'static> AiCodeBlock<S> {
    pub fn new(
        props: AiCodeBlockProps,
        read_state: impl Fn(&S) -> AiCodeBlockState + 'static,
        toggle_fullscreen: impl Fn(&mut S) + 'static,
        set_dialect: impl Fn(&mut S, SqlDialect) + 'static,
        toggle_dialect_open: impl Fn(&mut S) + 'static,
        close_dialect: impl Fn(&mut S) + 'static,
        copy_pressed: impl Fn(&mut S) -> u64 + 'static,
    ) -> Self {
        Self {
            key: "ai-code-block".to_string(),
            props,
            read_state: Rc::new(read_state),
            toggle_fullscreen: Rc::new(toggle_fullscreen),
            set_dialect: Rc::new(set_dialect),
            toggle_dialect_open: Rc::new(toggle_dialect_open),
            close_dialect: Rc::new(close_dialect),
            copy_pressed: Rc::new(copy_pressed),
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
    }

    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let state = (self.read_state)(s);
        self.build_with_state(&state, dark, layer)
    }

    pub fn build_with_state(self, state: &AiCodeBlockState, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let is_sql = is_sql_code_block(&self.props.language, &self.props.code);
        if state.fullscreen {
            self.fullscreen_tree(k, state, is_sql, layer)
        } else {
            self.inline_tree(k, state, is_sql, layer)
        }
    }

    pub(crate) fn build_in_transcript(
        mut self,
        state: &AiCodeBlockState,
        dark: bool,
        layer: &mut Vec<El>,
    ) -> El {
        if !state.fullscreen {
            return self.build_with_state(state, dark, layer);
        }
        let k = kit(dark);
        let is_sql = is_sql_code_block(&self.props.language, &self.props.code);
        let mut inline_state = state.clone();
        inline_state.dialect_open = false;
        let inline = self.inline_tree(k, &inline_state, is_sql, layer);
        let root = format!("{}-fullscreen", self.key);
        self.key.push_str("-overlay");
        let toggle = self.toggle_fullscreen.clone();
        let mut popovers = Vec::new();
        let content = if is_sql {
            read_only_sql_code_block(&self.props.code, None, dark)
                .key(format!("{}-sql", self.key))
                .flex_height()
        } else {
            self.content(k, false, true)
        };
        layer.push(
            self.fullscreen_frame(k, state, is_sql, &mut popovers, content)
                .key(root)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .role("dialog")
                .label(t("chat.fullscreen"))
                .modal(false, move |state: &mut S| toggle(state)),
        );
        layer.extend(popovers);
        inline
    }

    fn inline_tree(
        &self,
        k: &Kit,
        state: &AiCodeBlockState,
        is_sql: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let mut root =
            layout::flexible_column(self.key.clone()).framed(k, k.radius.sm, k.c.bg_base);
        if self.props.is_streaming {
            root = root.looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
        }
        root.child(self.header(k, state, is_sql, layer, false))
            .child(self.content(k, is_sql, false))
    }

    fn fullscreen_tree(
        &self,
        k: &Kit,
        state: &AiCodeBlockState,
        is_sql: bool,
        layer: &mut Vec<El>,
    ) -> El {
        self.fullscreen_frame(k, state, is_sql, layer, self.content(k, is_sql, true))
    }

    fn fullscreen_frame(
        &self,
        k: &Kit,
        state: &AiCodeBlockState,
        is_sql: bool,
        layer: &mut Vec<El>,
        content: El,
    ) -> El {
        layout::full_column(format!("{}-fullscreen", self.key))
            .h_full()
            .fill(k.c.bg_base)
            .child(self.header(k, state, is_sql, layer, true))
            .child(content)
    }

    fn header(
        &self,
        k: &Kit,
        state: &AiCodeBlockState,
        is_sql: bool,
        layer: &mut Vec<El>,
        fullscreen: bool,
    ) -> El {
        let mut header = layout::full_row(format!("{}-header", self.key))
            .items_center()
            .justify_between()
            .gap(8.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .px(if fullscreen { 12.0 } else { 8.0 })
            .py(if fullscreen { 6.0 } else { 4.0 });
        if !fullscreen {
            header = header.min_w(0.0).flex_wrap().fill(k.c.layer_01);
        }

        let mut left = layout::control_group(format!("{}-header-left", self.key), 6.0)
            .child(
                icon(&ICON_CODE, if fullscreen { 14.0 } else { 12.0 })
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .child(
                text(display_label(&self.props.language, is_sql))
                    .key(format!("{}-label", self.key))
                    .font(if fullscreen {
                        k.ty.text_small_medium
                    } else {
                        k.ty.text_xsmall_medium
                    })
                    .color(k.c.text_muted)
                    .truncate(),
            );
        left.push_if(is_sql, || self.dialect_select(k, state, fullscreen, layer));
        header = header.child(left);

        let show_actions = fullscreen || (self.props.show_actions && !self.props.is_streaming);
        header.push_if(show_actions, || self.actions(k, state, is_sql, fullscreen));
        header
    }

    fn dialect_select(
        &self,
        k: &Kit,
        state: &AiCodeBlockState,
        fullscreen: bool,
        layer: &mut Vec<El>,
    ) -> El {
        let labels: Vec<&str> = SqlDialect::ALL.iter().map(|d| d.label()).collect();
        let values: Vec<&str> = SqlDialect::ALL.iter().map(|d| d.value()).collect();
        let set_dialect = self.set_dialect.clone();
        let close_dialect = self.close_dialect.clone();
        let close_dialect_for_close = self.close_dialect.clone();
        let toggle_dialect_open = self.toggle_dialect_open.clone();
        let mut select = Select::new(format!("{}-dialect-field", self.key), &labels)
            .values(&values)
            .current(Some(state.selected_dialect.label()))
            .label(t("chat.selectDialect"))
            .width(if fullscreen { 128.0 } else { 112.0 })
            .open(state.dialect_open);
        select = select.on_toggle(move |s: &mut S| toggle_dialect_open(s));
        select = select.on_close(move |s: &mut S| close_dialect_for_close(s));
        select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
            apply_dialect_choice(set_dialect.clone(), close_dialect.clone(), s, value);
        });
        select.build(k, layer)
    }

    fn actions(&self, k: &Kit, state: &AiCodeBlockState, is_sql: bool, fullscreen: bool) -> El {
        let mut actions = layout::control_group(format!("{}-actions", self.key), 2.0);

        if is_sql {
            if let Some(on_run_code) = self.callbacks.on_run_code.clone() {
                let code = self.props.code.clone();
                let language = run_language(&self.props.language).to_owned();
                let mut run = self.tiny_button(
                    k,
                    format!("{}-run", self.key),
                    t("chat.runCode"),
                    Some(&ICON_PLAY),
                    k.c.success.fg,
                    fullscreen.then(|| t("chat.runCode").to_owned()),
                );
                run = run.on_press(move |s: &mut S| {
                    on_run_code(s, code.clone(), language.clone());
                });
                actions = actions.child(run);
            }
        }

        if is_sql {
            if let Some(on_insert_sql) = self.callbacks.on_insert_sql.clone() {
                let code = self.props.code.clone();
                let mut insert = self.tiny_button(
                    k,
                    format!("{}-insert", self.key),
                    t("chat.insertSql"),
                    None,
                    k.c.text_accent,
                    Some(t("chat.insertSql").to_owned()),
                );
                insert = insert.on_press(move |s: &mut S| {
                    on_insert_sql(s, code.clone());
                });
                actions = actions.child(insert);
            }
        }

        if is_sql {
            if let Some(on_new_query) = self.callbacks.on_new_query.clone() {
                let code = self.props.code.clone();
                let mut new_query = self.tiny_button(
                    k,
                    format!("{}-new-query", self.key),
                    t("chat.newQuery"),
                    Some(&ICON_PLUS),
                    k.c.text_muted,
                    fullscreen.then(|| t("chat.newQuery").to_owned()),
                );
                new_query = new_query.on_press(move |s: &mut S| {
                    on_new_query(s, code.clone());
                });
                actions = actions.child(new_query);
            }
        }

        let copy_icon = if state.copied {
            &ICON_CHECK
        } else {
            &ICON_COPY
        };
        let copy_text = if fullscreen && !state.copied {
            Some(t("chat.copyCode").to_owned())
        } else {
            None
        };
        let mut copy = self.tiny_button(
            k,
            format!("{}-copy", self.key),
            t("chat.copyCode"),
            Some(copy_icon),
            k.c.text_muted,
            copy_text,
        );
        if let Some(on_copy) = self.callbacks.on_copy.clone() {
            let code = self.props.code.clone();
            let copy_pressed = self.copy_pressed.clone();
            copy = copy.on_press(move |s: &mut S| {
                let request = copy_pressed(s);
                on_copy(s, code.clone(), request);
            });
        }
        actions = actions.child(copy);

        let (toggle_icon, toggle_label) = if fullscreen {
            (&ICON_MINIMIZE_2, t("chat.exitFullscreen"))
        } else {
            (&ICON_MAXIMIZE_2, t("chat.fullscreen"))
        };
        let toggle_text = fullscreen.then(|| toggle_label.to_owned());
        let toggle_fullscreen = self.toggle_fullscreen.clone();
        let toggle_key = format!("{}-fullscreen-toggle", self.key);
        let toggle_by_key = toggle_fullscreen.clone();
        let toggle = self
            .tiny_button(
                k,
                toggle_key.clone(),
                toggle_label,
                Some(toggle_icon),
                k.c.text_muted,
                toggle_text,
            )
            .on_press(move |s: &mut S| {
                toggle_fullscreen(s);
            });
        actions = actions.child(crate::ui::dialog::focused_enter(
            toggle,
            toggle_key,
            move |state, _| toggle_by_key(state),
        ));

        actions
    }

    fn tiny_button(
        &self,
        k: &Kit,
        key: String,
        label: &str,
        glyph: Option<&'static rune::Icon>,
        icon_color: Color,
        text_label: Option<String>,
    ) -> El {
        let label_key = format!("{key}-label");
        let mut button = crate::ui::button::action(key, label.to_owned())
            .items_center()
            .gap(4.0)
            .px(6.0)
            .py(2.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.c.hover);
        button.push_some(glyph, |glyph| {
            icon(glyph, 10.0).color(icon_color).a11y_hidden()
        });
        if let Some(text_label) = text_label {
            button =
                button.child(styled_text(text_label, k.ty.text_xsmall, icon_color).key(label_key));
        }
        button
    }

    fn content(&self, k: &Kit, is_sql: bool, fullscreen: bool) -> El {
        let mut content = layout::flexible_column(format!("{}-content", self.key));
        if !fullscreen && is_sql {
            content = content.max_h(240.0).scroll_xy();
        }
        if fullscreen {
            content = content.flex_height().scroll_xy();
        }
        if !is_sql {
            content = content
                .px(if fullscreen { 16.0 } else { 8.0 })
                .py(if fullscreen { 16.0 } else { 8.0 });
        }
        let mut code = crate::ui::typography::code(k, self.props.code.clone())
            .key(format!("{}-code", self.key))
            .selectable(true);
        if !is_sql {
            code = code.wrap();
        }
        content.child(code)
    }
}
