

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{Key, KeyEvent};

use super::column_presentation_dialog::{
    ColumnPresentationDraft, InterpretationChoice, PresentationMode, SourceTimeZoneChoice,
    TimeZoneKindChoice, ValuePresentationSnapshot,
};
use super::column_presentation_dialog_state::{
    ColumnPresentationDialogState, ColumnPresentationDraftPatch, ColumnPresentationSelect,
    DISPLAY_IANA_PLACEHOLDER,
};
use super::column_presentation_plan::{
    format_column_presentation_sample_value, ColumnPresentationPreview, TimestampPresenter,
};
use crate::support::value_presentation::column_presentation::map_presentation_result;
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::dialog::Dialog;
use crate::ui::toggle::{RadioGroup, RadioItem};

const BODY_MAX_HEIGHT: f32 = 448.0;
const BODY_MIN_WIDTH: f32 = 320.0;
const FIELD_HEIGHT: f32 = 36.0;

use crate::components::presentation_choices::select;

pub struct ColumnPresentationDialog<'a, S: 'static> {
    state: &'a ColumnPresentationDialogState,
    snapshot: Option<&'a ValuePresentationSnapshot>,
    registry: Option<&'a ValuePresentationRegistry>,
    presenter: Option<TimestampPresenter>,
    is_known_time_zone: Rc<dyn Fn(&str) -> bool>,
    host: Option<Rc<dyn Fn(&mut S) -> &mut ColumnPresentationDialogState>>,
}

impl<'a, S: 'static> ColumnPresentationDialog<'a, S> {
    pub fn new(state: &'a ColumnPresentationDialogState) -> Self {
        Self {
            state,
            snapshot: None,
            registry: None,
            presenter: None,
            is_known_time_zone: Rc::new(|_| false),
            host: None,
        }
    }

    crate::ui::setters! {
        pub snapshot: &'a ValuePresentationSnapshot => Some;
        pub registry: &'a ValuePresentationRegistry => Some;
        pub presenter: TimestampPresenter => Some;
        pub is_known_time_zone: Rc<dyn Fn(&str) -> bool>;
    }

    pub fn host_mut(
        mut self,
        f: impl Fn(&mut S) -> &mut ColumnPresentationDialogState + 'static,
    ) -> Self {
        self.host = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let state = self.state;
        if !state.is_open() {
            return;
        }
        let Some(host) = &self.host else {
            return;
        };
        let Some(snapshot) = self.snapshot else {
            return;
        };
        let Some(registry) = self.registry else {
            return;
        };
        let k = kit(dark);
        let draft = state.draft();
        let inherited = (draft.mode == PresentationMode::Inherit)
            .then(|| state.current_plan(snapshot, registry, self.presenter.as_ref()));
        let source_label = state.source_label(inherited.as_ref());
        let (sample, has_sample) = state.sample();
        let original = format_column_presentation_sample_value(&sample);
        let preview = match inherited {
            Some(plan) => map_presentation_result(plan.present(&sample), sample),
            None => state.preview_sample(snapshot, registry, self.presenter.as_ref(), sample),
        };

        let mut select_layer: Vec<El> = Vec::new();
        let mut body = col().w_full().min_w(BODY_MIN_WIDTH).gap(16.0);

        if !state.time_enabled(snapshot) {
            body = body.child(self.not_enabled_block(dark, host, snapshot));
        }
        body.push_if(state.contribution_missing(registry), || {
            self.status_box(
                k,
                "column-presentation-contribution-missing",
                t("settings.valuePresentation.contributionMissing"),
            )
        });
        body = body.child(
            typography::secondary(
                k,
                format!(
                    "{}: {}",
                    t("columnPresentation.effectiveSource"),
                    source_label
                ),
            )
            .key("column-presentation-effective-source"),
        );
        body = body.child(self.mode_group(k, host, &draft));
        if draft.mode == PresentationMode::Custom {
            body = body.child(self.custom_form(dark, host, &draft, &mut select_layer));
        }
        body = body.child(self.preview_block(k, &draft, &preview, original, has_sample));
        body.push_if(state.save_disabled(), || {
            self.status_box(
                k,
                "column-presentation-no-source",
                t("columnPresentation.noSource"),
            )
        });
        if let Some(error) = state.error() {
            if let Some(banner) = Banner::new("column-presentation-error", error)
                .variant(BannerVariant::Plain)
                .build(k)
            {
                body = body.child(banner);
            }
        }

        let title = format!(
            "{} — {}",
            t("columnPresentation.title"),
            state.config().column_name
        );
        let close_host = Rc::clone(host);
        Dialog::new("column-presentation-dialog", title)
            .open_at(state.open_epoch())
            .fit_body(BODY_MAX_HEIGHT)
            .on_close(move |state: &mut S| close_host(state).close())
            .child(body)
            .footer(self.actions_row(dark, host))
            .build(k, layer);
        layer.extend(select_layer);
    }

    fn status_box(&self, k: &Kit, key: &str, message: &str) -> El {
        col()
            .key(key)
            .role("status")
            .w_full()
            .radius(k.radius.md)
            .fill(k.c.bg_deep)
            .border(1.0, k.c.border_muted)
            .px(12.0)
            .py(8.0)
            .child(typography::secondary(k, message.to_owned()).key(format!("{key}-text")))
    }

    fn not_enabled_block(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut ColumnPresentationDialogState>,
        snapshot: &ValuePresentationSnapshot,
    ) -> El {
        let k = kit(dark);
        let state = self.state;
        let options = state.default_enable_options(snapshot);
        let enable_host = Rc::clone(host);
        let mut enable = button::regular(
            t("columnPresentation.enable").to_string(),
            ButtonVariant::Contrast,
        )
        .help(t("columnPresentation.enable").to_string())
        .disabled(state.enabling())
        .build_keyed(k, "column-presentation-enable");
        enable = enable.on_press(move |state: &mut S| {
            enable_host(state).enable_time_display_with(options.clone());
        });
        let mut block = col()
            .key("column-presentation-not-enabled")
            .role("status")
            .w_full()
            .gap(8.0)
            .radius(k.radius.md)
            .fill(k.c.bg_deep)
            .border(1.0, k.c.border_muted)
            .px(12.0)
            .py(8.0)
            .child(
                typography::secondary(k, t("columnPresentation.notEnabled").to_string())
                    .key("column-presentation-not-enabled-text"),
            )
            .child(enable);
        block.push_some(state.enable_error(), |enable_error| {
            k.error_text(enable_error.to_string(), k.ty.text_xsmall)
                .key("column-presentation-enable-error")
                .role("alert")
        });
        block
    }

    fn mode_group(
        &self,
        k: &Kit,
        host: &Rc<dyn Fn(&mut S) -> &mut ColumnPresentationDialogState>,
        draft: &ColumnPresentationDraft,
    ) -> El {
        let mut group = RadioGroup::new("column-presentation-mode")
            .label(t("columnPresentation.mode").to_string());
        for (mode, key) in [
            (PresentationMode::Inherit, "inherit"),
            (PresentationMode::Raw, "raw"),
            (PresentationMode::Custom, "custom"),
        ] {
            let select_host = Rc::clone(host);
            let item = RadioItem::new(
                t(&format!("columnPresentation.mode.{key}")).to_string(),
                draft.mode == mode,
            )
            .description(t(&format!("columnPresentation.mode.{key}.hint")).to_string())
            .on_select(move |state: &mut S| {
                select_host(state).update_draft(ColumnPresentationDraftPatch {
                    mode: Some(mode),
                    ..ColumnPresentationDraftPatch::default()
                });
            });
            group = group.item(item);
        }
        group.build(k)
    }

    fn custom_form(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut ColumnPresentationDialogState>,
        draft: &ColumnPresentationDraft,
        select_layer: &mut Vec<El>,
    ) -> El {
        use ColumnPresentationDialogState as State;
        use ColumnPresentationSelect as Field;

        let k = kit(dark);
        let state = self.state;
        let labelled = |key: &str, label: &str, field: El| {
            col()
                .w_full()
                .gap(4.0)
                .child(typography::caption(k, label.to_owned()).key(format!("{key}-label")))
                .child(field)
        };
        let mut menu = |slot| {
            let (key, label) = match slot {
                Field::Interpretation => (
                    "column-presentation-interpretation",
                    t("settings.valuePresentation.rules.editor.interpretation"),
                ),
                Field::Format => (
                    "column-presentation-format",
                    t("settings.valuePresentation.format"),
                ),
                Field::DisplayTimeZone => (
                    "column-presentation-display-timezone",
                    t("settings.valuePresentation.displayTimeZone"),
                ),
                Field::SourceTimeZone => (
                    "column-presentation-source-timezone",
                    t("columnPresentation.sourceTimeZone"),
                ),
            };
            let picker = match slot {
                Field::Interpretation => select(key, draft.interpretation),
                Field::Format => select(key, draft.format),
                Field::DisplayTimeZone => select(key, draft.display_time_zone_kind),
                Field::SourceTimeZone => select(key, draft.source_time_zone_kind),
            };
            let toggle = Rc::clone(host);
            let close = Rc::clone(host);
            let choose = Rc::clone(host);
            let field = picker
                .label(label)
                .open(state.is_select_open(slot))
                .on_toggle(move |s: &mut S| toggle(s).toggle_select(slot))
                .on_close(move |s: &mut S| close(s).set_select_open(slot, false))
                .on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                    choose(s).choose_select(slot, value)
                })
                .build(k, select_layer);
            labelled(key, label, field)
        };
        let zone_name = |key: &str,
                         read: fn(&State) -> &rune::TextEdit,
                         edit: fn(&mut State) -> &mut rune::TextEdit| {
            let owner = Rc::clone(host);
            let field = TextField::standard(key, read(state))
                .height(FIELD_HEIGHT)
                .placeholder(DISPLAY_IANA_PLACEHOLDER.to_owned())
                .on_edit(move |s: &mut S| edit(owner(s)))
                .build(dark);
            labelled(key, t("settings.valuePresentation.ianaName"), field)
        };
        let mut form = col()
            .w_full()
            .gap(12.0)
            .child(menu(Field::Interpretation))
            .child(menu(Field::Format))
            .child(menu(Field::DisplayTimeZone));
        form.push_if(
            draft.display_time_zone_kind == TimeZoneKindChoice::Iana,
            || {
                zone_name(
                    "column-presentation-display-iana-name",
                    State::display_iana_name_edit_ref,
                    State::display_iana_name_edit,
                )
            },
        );
        if state.show_source_time_zone() {
            form = form.child(menu(Field::SourceTimeZone));
            form.push_if(
                draft.source_time_zone_kind == SourceTimeZoneChoice::Iana,
                || {
                    zone_name(
                        "column-presentation-source-iana-name",
                        State::source_iana_name_edit_ref,
                        State::source_iana_name_edit,
                    )
                },
            );
        }
        form
    }

    fn preview_block(
        &self,
        k: &Kit,
        draft: &ColumnPresentationDraft,
        preview: &ColumnPresentationPreview,
        original: String,
        has_sample: bool,
    ) -> El {
        let mut head = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(typography::secondary(
                k,
                t("columnPresentation.original").to_string(),
            ))
            .child(typography::code(k, original).key("column-presentation-original"));
        if draft.mode == PresentationMode::Custom {
            let badge = match draft.interpretation {
                InterpretationChoice::UnixSeconds => {
                    Some(t("settings.valuePresentation.preview.unixSeconds"))
                }
                InterpretationChoice::UnixMilliseconds => {
                    Some(t("settings.valuePresentation.preview.unixMilliseconds"))
                }
                _ => None,
            };
            head.push_some(badge, |badge| {
                typography::accent_caption(k, badge.to_string())
                    .key("column-presentation-preview-unix-badge")
            });
        }
        let mut block = crate::ui::layout::stack("column-presentation-preview", 6.0)
            .radius(k.radius.md)
            .fill(k.c.bg_deep)
            .border(1.0, k.c.border_muted)
            .px(12.0)
            .py(12.0)
            .child(head);
        let result = self.preview_result_text(k, preview, has_sample);
        block = block.child(
            styled_text(result.text, k.ty.mono, result.color)
                .key("column-presentation-preview-result"),
        );
        block
    }

    fn preview_result_text(
        &self,
        k: &Kit,
        preview: &ColumnPresentationPreview,
        has_sample: bool,
    ) -> PreviewResultText {
        if !has_sample {
            return PreviewResultText {
                text: t("columnPresentation.preview.noSample").to_string(),
                color: k.c.text_muted,
            };
        }
        match preview {
            ColumnPresentationPreview::Text { text, .. } => PreviewResultText {
                text: text.clone(),
                color: k.c.text_base,
            },
            ColumnPresentationPreview::Unchanged { reason, .. } => PreviewResultText {
                text: match reason {
                    Some(reason) => {
                        format!("{}: {reason}", t("columnPresentation.preview.unchanged"))
                    }
                    None => t("columnPresentation.preview.unchanged").to_string(),
                },
                color: k.c.text_muted,
            },
            ColumnPresentationPreview::Invalid { problems, .. } => PreviewResultText {
                text: format!(
                    "{}: {}",
                    t("settings.valuePresentation.preview.invalid"),
                    crate::support::value_presentation::contracts::problems_summary(problems)
                ),
                color: k.c.danger.fg,
            },
            ColumnPresentationPreview::Unavailable { .. } => PreviewResultText {
                text: t("settings.valuePresentation.preview.unavailable").to_string(),
                color: k.c.text_muted,
            },
        }
    }

    fn actions_row(
        &self,
        dark: bool,
        host: &Rc<dyn Fn(&mut S) -> &mut ColumnPresentationDialogState>,
    ) -> El {
        let k = kit(dark);
        let state = self.state;
        let save_host = Rc::clone(host);
        let known = Rc::clone(&self.is_known_time_zone);
        let mut save = button::regular(
            t("columnPresentation.save").to_string(),
            ButtonVariant::Contrast,
        )
        .help(t("columnPresentation.save").to_string())
        .disabled(state.save_disabled() || state.saving())
        .build_keyed(k, "column-presentation-save");
        save = save.on_press(move |state: &mut S| {
            let known = Rc::clone(&known);
            save_host(state).save(&*known);
        });
        let cancel_host = Rc::clone(host);
        let mut cancel = button::regular(t("common.cancel").to_string(), ButtonVariant::Ghost)
            .help(t("common.cancel").to_string())
            .build_keyed(k, "column-presentation-cancel");
        cancel = cancel.on_press(move |state: &mut S| cancel_host(state).close());
        let save_key_host = Rc::clone(host);
        let save_key_known = Rc::clone(&self.is_known_time_zone);
        save = save.on_key(move |state: &mut S, event: &KeyEvent, _tx: &mut Tx| {
            if event.key == Key::Enter {
                let known = Rc::clone(&save_key_known);
                save_key_host(state).save(&*known);
                true
            } else {
                false
            }
        });
        let cancel_key_host = Rc::clone(host);
        cancel = cancel.on_key(move |state: &mut S, event: &KeyEvent, _tx: &mut Tx| {
            if event.key == Key::Enter {
                cancel_key_host(state).close();
                true
            } else {
                false
            }
        });
        row().w_full().gap(8.0).child(save).child(cancel)
    }
}

struct PreviewResultText {
    text: String,
    color: rune::Color,
}
