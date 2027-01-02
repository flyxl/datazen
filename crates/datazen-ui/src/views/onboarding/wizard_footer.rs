

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::icons::ICON_X;

use super::onboarding_layout::{chrome_text, WIZARD_FOOTER_HEIGHT, WIZARD_FOOTER_PX};
use super::onboarding_wizard::{visible_step_number, FooterWiring, Step};
use super::wizard_state::step_label_key;

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

pub struct WizardFooter<S: 'static> {
    step: Step,
    can_continue: bool,
    show_continue: bool,
    show_finish: bool,
    busy: bool,
    on_skip: Option<ActionFn<S>>,
    on_back: Option<ActionFn<S>>,
    on_continue: Option<ActionFn<S>>,
    on_finish: Option<ActionFn<S>>,
}

impl<S: 'static> WizardFooter<S> {
    pub fn new(step: Step) -> Self {
        Self {
            step,
            can_continue: false,
            show_continue: false,
            show_finish: false,
            busy: false,
            on_skip: None,
            on_back: None,
            on_continue: None,
            on_finish: None,
        }
    }

    pub fn from_wiring(wiring: FooterWiring<S>) -> Self {
        Self {
            step: wiring.step,
            can_continue: wiring.can_continue,
            show_continue: wiring.show_continue,
            show_finish: wiring.show_finish,
            busy: wiring.busy,
            on_skip: wiring.on_skip,
            on_back: wiring.on_back,
            on_continue: wiring.on_continue,
            on_finish: wiring.on_finish,
        }
    }

    crate::ui::setters! {
        pub can_continue: bool;
        pub show_continue: bool;
        pub show_finish: bool;
        pub busy: bool;
    }

    crate::ui::callbacks! {
        on_skip(&mut S);
        on_back(&mut S);
        on_continue(&mut S);
        on_finish(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let WizardFooter {
            step,
            can_continue,
            show_continue,
            show_finish,
            busy,
            on_skip,
            on_back,
            on_continue,
            on_finish,
        } = self;

        let step_index = visible_step_number(step).unwrap_or(0);
        let show_steps = step_index > 0;

        let mut indicator = row()
            .key("onboarding-step-indicator")
            .gap(8.0)
            .center_y();
        for i in [1u8, 2u8] {
            indicator = indicator.child(step_dot(&k, dark, i, step_index));
        }
        if !show_steps {
            indicator = indicator.opacity(0.0).a11y_hidden();
        }
        let indicator = indicator.child(
            text(t(step_label_key(step)).to_owned())
                .key("onboarding-step-label")
                .font(chrome_text())
                .ml(4.0)
                .color(k.c.text_faint),
        );

        let spacer = rune::el().key("onboarding-footer-spacer").grow(1.0);

        let mut actions = row().key("onboarding-footer-actions").gap(10.0).center_y();

        actions.push_if(step != Step::S3, || skip_button(&k, on_skip));
        if step != Step::S0 && step != Step::S3 {
            let mut back = Button::new(t("onboarding.common.back").to_owned())
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::ExtraLarge);
            back = back.on_optional_press(&on_back);
            actions = actions.child(back.build_keyed(&k, "onboarding-back"));
        }
        if show_continue {
            let continue_ = Button::new(t("onboarding.common.continue").to_owned())
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::ExtraLarge)
                .disabled(!can_continue)
                .on_optional_press(&on_continue);
            actions = actions.child(continue_.build_keyed(
                &super::onboarding_layout::primary_kit(k),
                "onboarding-continue",
            ));
        }
        if show_finish {
            let finish = Button::new(t("onboarding.common.finish").to_owned())
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::ExtraLarge)
                .disabled(busy)
                .on_optional_press(&on_finish);
            actions = actions.child(finish.build_keyed(
                &super::onboarding_layout::primary_kit(k),
                "onboarding-finish",
            ));
        }

        row()
            .key("onboarding-footer")
            .w_full()
            .shrink()
            .h(WIZARD_FOOTER_HEIGHT)
            .center_y()
            .gap(16.0)
            .px(WIZARD_FOOTER_PX)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.surface_base)
            .child(indicator)
            .child(spacer)
            .child(actions)
    }
}

fn step_dot(k: &Kit, dark: bool, i: u8, step_index: u8) -> El {
    let (width, fill) = if step_index == i {
        (20.0, k.c.bg_accent)
    } else if step_index > i {
        (7.0, k.c.bg_accent.alpha(0.40))
    } else {
        (7.0, crate::ui::palette::edge_solid(dark))
    };
    rune::el()
        .key(format!("onboarding-footer-dot-{i}"))
        .size(width, 7.0)
        .radius(999.0)
        .fill(fill)
}

fn skip_button<S: 'static>(k: &Kit, on_skip: Option<ActionFn<S>>) -> El {
    let skip = row()
        .key("onboarding-skip")
        .gap(6.0)
        .center_y()
        .px(6.0)
        .py(10.0)
        .shrink()
        .child(
            icon(&ICON_X, 12.0)
                .key("onboarding-footer-skip-icon")
                .color(k.c.text_faint),
        )
        .child(
            text(t("onboarding.common.skip").to_owned())
                .font(TextStyle::new(12.0, 400.0).lh(18.0))
                .color(k.c.text_faint),
        )
        .role("button")
        .radius(crate::ui::BUTTON_RADIUS)
        .focusable(true)
        .on_optional_press(&on_skip);
    skip
}
