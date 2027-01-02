
#![allow(dead_code)]

use crate::ui::button::{KeyedButton, OptionalPress};
use std::rc::Rc;
use std::sync::OnceLock;

use rune::{rich, ScrollSpec, Span, TextEdit};

use crate::ui::prelude::*;

use crate::components::connection::connection_form_body::{
    ConnectionFormBody, FormAction, FormBodyVm,
};
use crate::components::connection::file_connection_fields::FileFieldsAction;
use crate::components::db_type_badge::DbTypeBadge;
use crate::icons::ICON_FLASK_CONICAL;

use super::step_tag::step_tag;

const SUBTITLE_MAX_W: f32 = 420.0;

const SIDEBAR_W: f32 = 220.0;

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type StepVmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ManualStepVm + 'static>;
type FormVmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut FormBodyVm + 'static>;
type FormActionFn<S> = Rc<dyn Fn(&mut S, FormAction) + 'static>;
type QueryEditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestOutcome {
    Ok,
    Fail,
}

#[derive(Clone, Debug)]
pub struct ManualStepVm {
    pub driver_query: TextEdit,
    pub available_drivers: Option<Vec<String>>,
    pub tested: bool,
    pub testing: bool,
    pub test_result: Option<TestOutcome>,
}

impl Default for ManualStepVm {
    fn default() -> Self {
        ManualStepVm {
            driver_query: TextEdit::new(String::new()),
            available_drivers: None,
            tested: false,
            testing: false,
            test_result: None,
        }
    }
}

impl ManualStepVm {
    pub fn begin_test(&mut self) {
        self.testing = true;
        self.test_result = None;
    }

    pub fn test_succeeded(&mut self) {
        self.tested = true;
        self.test_result = Some(TestOutcome::Ok);
        self.testing = false;
    }

    pub fn test_failed(&mut self) {
        self.tested = false;
        self.test_result = Some(TestOutcome::Fail);
        self.testing = false;
    }

    pub fn db_types(&self) -> Vec<(&'static str, &'static str)> {
        filter_db_types(
            all_db_types().iter().copied().filter(|(value, _)| {
                self.available_drivers.as_ref().is_none_or(|drivers| drivers.iter().any(|driver| driver.as_str() == *value))
            }),
            &self.driver_query.text,
        )
    }
}

pub const DB_TYPE_POPULARITY_ORDER: [&str; 26] = [
    "mysql",
    "postgresql",
    "mariadb",
    "sqlite",
    "redis",
    "mongodb",
    "sqlserver",
    "clickhouse",
    "doris",
    "starrocks",
    "ob_oracle",
    "elasticsearch",
    "duckdb",
    "questdb",
    "cloudberry",
    "turso",
    "rqlite",
    "influxdb",
    "victoriametrics",
    "hbase",
    "manticore",
    "vector",
    "kiwi",
    "presto",
    "trino",
    "superset",
];

fn db_type_popularity_rank(id: &str) -> usize {
    DB_TYPE_POPULARITY_ORDER
        .iter()
        .position(|candidate| *candidate == id)
        .unwrap_or(usize::MAX)
}

pub fn sort_db_types_by_popularity(
    mut items: Vec<(&'static str, &'static str)>,
) -> Vec<(&'static str, &'static str)> {
    items.sort_by(|a, b| {
        db_type_popularity_rank(a.0)
            .cmp(&db_type_popularity_rank(b.0))
            .then_with(|| a.0.cmp(b.0))
    });
    items
}

pub fn filter_db_types_by_query<'a>(
    items: &[(&'a str, &'a str)],
    query: &str,
) -> Vec<(&'a str, &'a str)> {
    filter_db_types(items.iter().copied(), query)
}

fn filter_db_types<'a>(
    items: impl Iterator<Item = (&'a str, &'a str)>,
    query: &str,
) -> Vec<(&'a str, &'a str)> {
    let q = query.trim().to_lowercase();
    items
        .filter(|(value, label)| {
            q.is_empty() || label.to_lowercase().contains(&q) || value.to_lowercase().contains(&q)
        })
        .collect()
}

pub fn all_db_types() -> &'static [(&'static str, &'static str)] {
    static SORTED: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    SORTED.get_or_init(|| {
        DB_TYPE_POPULARITY_ORDER
            .into_iter()
            .filter_map(|id| crate::database_types::registered_label(id).map(|label| (id, label)))
            .collect()
    })
}

fn split_b_tags(raw: &str) -> (String, Option<std::ops::Range<usize>>) {
    let Some(open) = raw.find("<b>") else {
        return (raw.to_owned(), None);
    };
    let after = &raw[open + 3..];
    let Some(close) = after.find("</b>") else {
        return (raw.to_owned(), None);
    };
    let plain = format!("{}{}{}", &raw[..open], &after[..close], &after[close + 4..]);
    (plain, Some(open..open + close))
}

pub struct ManualConnectionStep<'a, S: 'static> {
    step: &'a ManualStepVm,
    form: &'a FormBodyVm,
    available_width: Option<f32>,
    on_step: Option<StepVmFn<S>>,
    on_form_vm: Option<FormVmFn<S>>,
    on_action: Option<FormActionFn<S>>,
    on_file_fields: Option<Rc<dyn Fn(&mut S, FileFieldsAction) + 'static>>,
    on_test: Option<ActionFn<S>>,
    on_save: Option<ActionFn<S>>,
}

impl<'a, S: 'static> ManualConnectionStep<'a, S> {
    pub fn new(step: &'a ManualStepVm, form: &'a FormBodyVm) -> Self {
        ManualConnectionStep {
            step,
            form,
            available_width: None,
            on_step: None,
            on_form_vm: None,
            on_action: None,
            on_file_fields: None,
            on_test: None,
            on_save: None,
        }
    }

    crate::ui::setters! {
        pub(crate) available_width: f32 => Some;
    }

    crate::ui::callbacks! {
        on_step<'b>(&'b mut S) -> &'b mut ManualStepVm;
        on_form_vm<'b>(&'b mut S) -> &'b mut FormBodyVm;
        on_action(&mut S, FormAction);
        on_file_fields(&mut S, FileFieldsAction);
        on_test(&mut S);
        on_save(&mut S);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let ManualConnectionStep {
            step,
            form,
            available_width,
            on_step,
            on_form_vm,
            on_action,
            on_file_fields,
            on_test,
            on_save,
        } = self;

        let query_edit: Option<QueryEditFn<S>> = on_step.as_ref().map(|f| {
            let f = f.clone();
            Rc::new(rune::edit_access(move |s: &mut S| &mut f(s).driver_query)) as QueryEditFn<S>
        });

        let selected_type = form.database_type.as_str();

        let mut body = ConnectionFormBody::<S>::new(form).is_window(true).onboarding_width(available_width);
        if let Some(vm_fn) = on_form_vm {
            body = body.on_vm(move |s: &mut S| vm_fn(s));
        }
        if let Some(action_fn) = on_action.clone() {
            body = body.on_action(move |s: &mut S, a| action_fn(s, a));
        }
        if let Some(file_fn) = on_file_fields {
            body = body.on_file_fields(move |s: &mut S, a| file_fn(s, a));
        }
        let body = body.build(dark, layer);

        let db_types = step.db_types();

        let mut list = col()
            .key("onboarding-step-s1-manual-driver-list")
            .grow(1.0)
            .min_h(0.0)
            .px(3.0)
            .pb(6.0)
            .scroll(ScrollSpec::default());
        if db_types.is_empty() {
            list = list.child(
                text(t("newConn.noDriversMatch").to_owned())
                    .key("onboarding-step-s1-manual-driver-empty")
                    .font(TextStyle::new(9.0, 400.0))
                    .px(9.0)
                    .py(6.0)
                    .color(k.c.text_muted),
            );
        } else {
            for (value, label) in db_types {
                let selected = selected_type == value;
                list = list.child(driver_button(&k, dark, value, label, selected, &on_action));
            }
        }

        let sidebar_width = available_width
            .map(|w| (w * 0.43).clamp(110.0, SIDEBAR_W))
            .unwrap_or(SIDEBAR_W);
        let form_width = available_width.map(|w| w - sidebar_width);
        let sidebar = col()
            .key("onboarding-step-s1-manual-sidebar")
            .w(sidebar_width)
            .shrink()
            .min_h(0.0)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.surface_base)
            .child(
                col()
                    .key("onboarding-step-s1-manual-driver-search")
                    .shrink()
                    .px(12.0)
                    .py(12.0)
                    .child(search_field(step, query_edit.as_ref(), dark)),
            )
            .child(list);

        let main = col()
            .key("onboarding-step-s1-manual-main")
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .child(
                col()
                    .key("onboarding-step-s1-manual-form")
                    .grow(1.0)
                    .min_h(0.0)
                    .px(24.0)
                    .pr(33.0)
                    .py(24.0)
                    .scroll(ScrollSpec::default())
                    .child(body),
            )
            .child(footer(k, step, on_test, on_save, form_width));

        col()
            .key("onboarding-step-s1-manual")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(step_tag(&k, t("onboarding.s1.stepLabel")))
            .child(
                text(t("onboarding.s1.title").to_owned())
                    .key("onboarding-step-s1-manual-title")
                    .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                    .mb(10.0)
                    .color(k.c.text_base),
            )
            .child(subtitle(&k))
            .child(
                crate::ui::layout::full_row("onboarding-step-s1-manual-frame")
                    .grow(1.0)
                    .min_h(0.0)
                    .radius(k.radius.lg)
                    .clip_rounded(k.radius.lg)
                    .border(1.0, k.c.border_base)
                    .px(1.0)
                    .py(1.0)
                    .child(sidebar)
                    .child(main),
            )
    }
}

fn search_field<S: 'static>(step: &ManualStepVm, edit: Option<&QueryEditFn<S>>, dark: bool) -> El {
    let mut field = TextField::standard(
        "onboarding-step-s1-manual-driver-search-input",
        &step.driver_query,
    )
    .height(32.0)
    .w_full()
    .pad_x(9.0)
    .text_style(TextStyle::new(9.0, 400.0).mono())
    .placeholder(t("newConn.searchDrivers"));
    match edit {
        Some(edit) => {
            let edit = edit.clone();
            field = field.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
        }
        None => field = field.disabled(true),
    }
    field.build(dark)
}

fn driver_button<S: 'static>(
    k: &Kit,
    dark: bool,
    value: &str,
    label: &str,
    selected: bool,
    on_action: &Option<FormActionFn<S>>,
) -> El {
    let mut button = row()
        .key(format!("onboard-driver-{value}"))
        .w_full()
        .center_y()
        .gap(7.5)
        .px(10.5)
        .py(6.0)
        .hover(k.c.bg_accent.alpha(0.06))
        .child(
            DbTypeBadge::new(value)
                .size(19.5)
                .key(format!("onboard-driver-{value}-badge"))
                .build(dark),
        )
        .child(
            text(label.to_owned())
                .key(format!("onboard-driver-{value}-label"))
                .font(TextStyle::new(9.75, 500.0))
                .color(if selected {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }),
        )
        .role("button")
        .focusable(true);
    if selected {
        button = button
            .fill(k.c.bg_accent.alpha(0.10))
            .border_sides([0.0, 0.0, 1.5, 0.0], k.c.bg_accent);
    }
    if let Some(cb) = on_action {
        let cb = cb.clone();
        let value = value.to_owned();
        button = button.on_press(move |s: &mut S| cb(s, FormAction::DatabaseType(value.clone())));
    }
    button
}

fn footer<S: 'static>(
    k: &Kit,
    step: &ManualStepVm,
    on_test: Option<ActionFn<S>>,
    on_save: Option<ActionFn<S>>,
    form_width: Option<f32>,
) -> El {
    let test = Button::new(if step.testing {
        t("newConn.testing").to_owned()
    } else {
        t("onboarding.s1.testBtn").to_owned()
    })
    .variant(ButtonVariant::Outline)
    .control_size(ControlSize::ExtraLarge)
    .icon(&ICON_FLASK_CONICAL)
    .disabled(step.testing)
    .on_optional_press(&on_test);

    let (result_text, result_color) = match step.test_result {
        Some(TestOutcome::Ok) => (
            format!("✓ {}", t("onboarding.s1.testSuccess")),
            k.c.success.fg,
        ),
        Some(TestOutcome::Fail) => (
            format!("✕ {}", t("onboarding.s1.testFail")),
            k.c.danger.fg,
        ),
        None => (String::new(), k.c.text_muted),
    };

    let save = Button::new(t("common.save").to_owned())
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::ExtraLarge)
        .disabled(!step.tested)
        .on_optional_press(&on_save);

    let compact = form_width.is_some_and(|w| w < 360.0);
    let padding = if form_width.is_some_and(|w| w < 270.0) {
        10.0
    } else {
        32.0
    };
    let test_width = form_width
        .map(|w| (w - 2.0 * padding - 82.0).clamp(96.0, 136.0))
        .unwrap_or(136.0);
    let result = text(result_text)
        .key("onboarding-step-s1-manual-test-result")
        .font(TextStyle::new(12.0, 400.0).lh(18.0).mono())
        .min_w(0.0)
        .wrap()
        .color(result_color);
    let test = test.build_keyed(k, "onboard-test-connection").w(test_width);
    let save = save.build_keyed(
        &crate::views::onboarding::onboarding_layout::primary_kit(k),
        "onboard-s1-save",
    );
    let actions = row().w_full().gap(12.0).center_y().child(test);
    let footer = crate::ui::layout::full_column("onboarding-step-s1-manual-footer")
        .shrink()
        .gap(4.0)
        .px(padding)
        .py(14.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .fill(k.c.surface_base);
    if compact {
        let footer = footer.child(actions.child(rune::el().flex_width()).child(save));
        if step.test_result.is_some() {
            footer.child(result)
        } else {
            footer
        }
    } else {
        footer.child(actions.child(result.grow(1.0)).child(save))
    }
}

fn subtitle(k: &Kit) -> El {
    let (plain, bold) = split_b_tags(t("onboarding.s1.subtitle"));
    let spans = match bold {
        Some(range) => vec![Span::new(range.start, range.end).weight(700.0)],
        None => Vec::new(),
    };
    rich(plain, spans)
        .key("onboarding-step-s1-manual-subtitle")
        .font(TextStyle::new(13.5, 400.0).lh(22.275))
        .min_w(0.0)
        .max_w(SUBTITLE_MAX_W)
        .wrap()
        .mb(20.0)
        .color(k.c.text_muted)
}
