

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::ScrollSpec;

use crate::components::connection::connection_import_fields::{
    ConnectionImportFields, ImportAction, ImportVm,
};
use crate::icons::{ICON_CIRCLE_CHECK, ICON_FLASK_CONICAL};
use crate::views::onboarding::onboarding_wizard::{ImportApp, ImportSource};
pub use crate::views::onboarding::wizard_state::ImportSummary;

use super::step_tag::step_tag;
use super::welcome_step::import_app_label;

const SUBTITLE_MAX_W: f32 = 420.0;

type StepVmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ImportStepVm + 'static>;
type VmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ImportVm + 'static>;
type ImportActionFn<S> = Rc<dyn Fn(&mut S, ImportAction) + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

pub const SOURCE_ORDER: [ImportSource; 6] = [
    ImportSource::File,
    ImportSource::App(ImportApp::Dbeaver),
    ImportSource::App(ImportApp::Datagrip),
    ImportSource::App(ImportApp::Navicat),
    ImportSource::App(ImportApp::Tableplus),
    ImportSource::App(ImportApp::Dbx),
];

pub fn source_id(source: ImportSource) -> &'static str {
    match source {
        ImportSource::File => "file",
        ImportSource::App(app) => app.source_id(),
    }
}

pub fn source_label<'a>(source: ImportSource, file_label: &'a str) -> &'a str {
    match source {
        ImportSource::File => file_label,
        ImportSource::App(app) => import_app_label(app),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    pub imported: u32,
    pub overwritten: u32,
    pub source_format: Option<String>,
}

pub fn import_summary(source: ImportSource, outcome: &ImportOutcome) -> ImportSummary {
    ImportSummary {
        imported: outcome.imported,
        overwritten: outcome.overwritten,
        source: outcome.source_format.clone().unwrap_or_else(|| {
            source_label(source, t("onboarding.s1.importFileSource")).to_owned()
        }),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportStepVm {
    pub source: ImportSource,
}

pub struct ImportStep<S: 'static> {
    step: ImportStepVm,
    imp: ImportVm,
    detecting: bool,
    import_result: Option<ImportSummary>,
    detected_apps: Vec<ImportApp>,
    on_step: Option<StepVmFn<S>>,
    on_vm: Option<VmFn<S>>,
    on_action: Option<ImportActionFn<S>>,
    on_submit: Option<ActionFn<S>>,
    on_source_change: Option<ActionFn<S>>,
    manual_file: Option<El>,
}

impl<S: 'static> ImportStep<S> {
    pub fn new(step: ImportStepVm, imp: ImportVm) -> Self {
        ImportStep {
            step,
            imp,
            detecting: false,
            import_result: None,
            detected_apps: Vec::new(),
            on_step: None,
            on_vm: None,
            on_action: None,
            on_submit: None,
            on_source_change: None,
            manual_file: None,
        }
    }

    crate::ui::setters! {
        pub detecting: bool;
        pub import_result: ImportSummary => Some;
        pub manual_file: El => Some;
        pub detected_apps: impl Into<Vec<ImportApp>> => Into::into;
    }

    crate::ui::callbacks! {
        on_step<'b>(&'b mut S) -> &'b mut ImportStepVm;
        on_source_change(&mut S);
        on_vm<'b>(&'b mut S) -> &'b mut ImportVm;
        on_action(&mut S, ImportAction);
        on_submit(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let ImportStep {
            step,
            mut imp,
            detecting,
            import_result,
            detected_apps,
            on_step,
            on_vm,
            on_action,
            on_submit,
            on_source_change,
            manual_file,
        } = self;

        imp.inline = true;

        let file_label = t("onboarding.s1.importFileSource");

        let written = import_result
            .as_ref()
            .map_or(0, |r| r.imported + r.overwritten);

        let mut fields = ConnectionImportFields::<S>::new(imp.clone());
        if let Some(vm_fn) = on_vm.clone() {
            fields = fields.on_vm(move |s: &mut S| vm_fn(s));
        }
        if let Some(action_fn) = on_action.clone() {
            fields = fields.on_action(move |s: &mut S, a| action_fn(s, a));
        }
        let fields = fields.build(dark);
        let using_manual_file = manual_file.is_some();

        let mut scroll = col()
            .key("onboarding-import-form-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .px(21.0)
            .pr(if written > 0 { 30.0 } else { 21.0 })
            .py(21.0)
            .child(fields);
        scroll.extend_children(manual_file);
        if written > 0 {
            scroll.push_some(import_result.as_ref(), |result| success_banner(&k, result));
        }

        let primary = if !using_manual_file && !imp.app_import && imp.selected_file.is_none() {
            t("connShare.chooseImportFile")
        } else {
            t("connShare.importAction")
        };
        let submit = Button::new(if imp.busy {
            t("onboarding.s1.importing").to_owned()
        } else {
            primary.to_owned()
        })
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::ExtraLarge)
        .icon(&ICON_FLASK_CONICAL)
        .disabled(imp.busy)
        .on_optional_press(&on_submit);

        let footer = crate::ui::layout::full_row("onboarding-import-footer")
            .shrink()
            .center_y()
            .gap(9.0)
            .border_sides([0.75, 0.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.surface_weak)
            .px(20.0)
            .py(12.0)
            .child(submit.build_keyed(
                &crate::views::onboarding::onboarding_layout::primary_kit(k),
                "onboarding-import-submit",
            ))
            .child(
                text(if detecting {
                    t("onboarding.s1.importDetecting").to_owned()
                } else {
                    String::new()
                })
                .key("onboarding-import-detecting")
                .font(TextStyle::new(9.0, 400.0).mono())
                .grow(1.0)
                .color(k.c.text_muted),
            );

        let form_card = col()
            .key("onboarding-import-form")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(k.radius.lg)
            .clip_rounded(k.radius.lg)
            .border(1.0, k.c.border_base)
            .fill(k.c.surface_base)
            .child(scroll)
            .child(footer);

        let mut picker = row()
            .key("onboarding-import-sources")
            .w_full()
            .flex_wrap()
            .gap(8.0)
            .mb(16.0);
        for source in SOURCE_ORDER {
            picker = picker.child(source_button(
                &k,
                source,
                file_label,
                step.source == source,
                &detected_apps,
                &on_step,
                &on_source_change,
            ));
        }

        col()
            .key("onboarding-step-s1-import")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(step_tag(&k, t("onboarding.s1.stepLabel")))
            .child(
                text(t("onboarding.s1.importTitle").to_owned())
                    .key("onboarding-step-s1-import-title")
                    .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                    .mb(10.0)
                    .color(k.c.text_base),
            )
            .child(
                text(t("onboarding.s1.importSubtitle").to_owned())
                    .key("onboarding-step-s1-import-subtitle")
                    .font(TextStyle::new(13.5, 400.0).lh(22.275))
                    .min_w(0.0)
                    .max_w(SUBTITLE_MAX_W)
                    .wrap()
                    .mb(20.0)
                    .color(k.c.text_muted),
            )
            .child(picker)
            .child(form_card)
    }
}

fn source_button<S: 'static>(
    k: &Kit,
    source: ImportSource,
    file_label: &str,
    selected: bool,
    detected_apps: &[ImportApp],
    on_step: &Option<StepVmFn<S>>,
    on_source_change: &Option<ActionFn<S>>,
) -> El {
    let id = source_id(source);
    let mut button = row()
        .key(format!("onboarding-import-source-{id}"))
        .center_y()
        .gap(4.5)
        .radius(crate::ui::BUTTON_RADIUS)
        .px(12.0)
        .py(6.0)
        .role("button")
        .focusable(true)
        .child(
            text(source_label(source, file_label).to_owned())
                .key(format!("onboarding-import-source-{id}-label"))
                .font(TextStyle::new(12.5, 500.0).lh(18.75))
                .color(if selected {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }),
        );
    if selected {
        button = button
            .border(1.0, k.c.bg_accent.alpha(0.55))
            .fill(k.c.bg_accent.alpha(0.10));
    } else {
        button = button
            .border(1.0, k.c.border_base)
            .fill(k.c.surface_base)
            .hover(k.c.surface_raised);
    }
    if let ImportSource::App(app) = source {
        if detected_apps.contains(&app) {
            button = button.child(
                icon(&ICON_CIRCLE_CHECK, 6.75)
                    .key(format!("onboarding-import-found-{id}"))
                    .color(k.c.success.fg),
            );
        }
    }
    if let Some(on_step) = on_step {
        let on_step = on_step.clone();
        let on_source_change = on_source_change.clone();
        button = button.on_press(move |s: &mut S| {
            on_step(s).source = source;
            if let Some(cb) = &on_source_change {
                cb(s);
            }
        });
    }
    button
}

fn success_banner(k: &Kit, result: &ImportSummary) -> El {
    let message = if result.imported > 0 {
        t("onboarding.s1.importSuccess")
            .replace("{count}", &result.imported.to_string())
            .replace("{source}", &result.source)
    } else {
        t("onboarding.s1.importUpdated")
            .replace("{count}", &result.overwritten.to_string())
            .replace("{source}", &result.source)
    };
    row()
        .key("onboarding-import-success")
        .w_full()
        .mt(12.0)
        .items_start()
        .gap(10.0)
        .radius(7.5)
        .border(1.0, k.c.success.fg.alpha(0.25))
        .fill(k.c.success.fg.alpha(0.10))
        .px(15.0)
        .py(15.0)
        .child(
            icon(&ICON_CIRCLE_CHECK, 15.0)
                .key("onboarding-import-success-icon")
                .mt(1.5)
                .shrink()
                .color(k.c.success.fg),
        )
        .child(
            text(message)
                .key("onboarding-import-success-text")
                .font(TextStyle::new(12.5, 400.0).lh(20.0))
                .min_w(0.0)
                .wrap()
                .color(k.c.success.fg),
        )
}
