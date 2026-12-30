use super::*;
use crate::ui::layout;
use crate::ui::typography::KitText;

impl<'a, S: 'static> SettingsContent<'a, S> {
    /// The appearance section: the child slot + the appearance
    /// contributions.
    pub(super) fn appearance_section_body(&mut self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut body = layout::stack("settings-section-appearance", 20.0);
        body = body.children(self.section.take());
        body = body.child(self.contributions_block(k, layer, ContributionTarget::Appearance));
        body
    }

    /// `renderSectionContributions(targetSection)`: the matched
    /// contributions below a divider, `None` (nothing rendered) when
    /// the list is empty.
    pub(super) fn contributions_block(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        target: ContributionTarget,
    ) -> El {
        let matched: Vec<&SettingsContribution> = self
            .contributions
            .iter()
            .filter(|contribution| contribution.target == target)
            .collect();
        if matched.is_empty() {
            // React returns null: no divider, no gap.
            return col().key(format!("settings-contributions-{:?}", target));
        }

        let mut block = layout::stack(format!("settings-contributions-{:?}", target), 24.0)
            .pt(16.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted); // border-t

        for contribution in matched {
            let mut group = layout::stack(
                format!("settings-contrib-{}", contribution.extension_id),
                16.0,
            );

            // The `renderGroup` arm: the prebuilt element alone.
            if let Some(group_el) = &contribution.group {
                group = group.child(group_el.clone());
                block = block.child(group);
                continue;
            }

            // The optional h4 title (with its description hint).
            if contribution.group_title.is_some() || contribution.group_description.is_some() {
                let title = contribution
                    .group_title
                    .clone()
                    .unwrap_or_else(|| contribution.extension_id.clone());
                let mut title_row = layout::aligned_row(
                    format!("settings-contrib-{}-title", contribution.extension_id),
                    4.0,
                )
                .child(k.base_text(title.clone(), TEXT_SM_SEMIBOLD));
                if let Some(description) = &contribution.group_description {
                    title_row = title_row.child(
                        crate::views::settings::setting_hint::SettingHint::new(
                            format!("settings-contrib-{}-title-hint", contribution.extension_id),
                            title,
                            description.clone(),
                        )
                        .build(k, layer),
                    );
                }
                group = group.child(title_row);
            }

            let mut items = layout::stack(
                format!("settings-contrib-{}-items", contribution.extension_id),
                12.0,
            );
            for item in &contribution.items {
                items = items.child(self.contribution_item(k, layer, contribution, item));
            }
            group = group.child(items);
            block = block.child(group);
        }
        block
    }

    /// One contribution item (the `item.type` arms).
    fn contribution_item(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        contribution: &SettingsContribution,
        item: &ContributionItem,
    ) -> El {
        let row_key = format!(
            "settings-contrib-{}-{}",
            contribution.extension_id, item.key
        );
        match &item.control {
            ContributionControl::Boolean(checked) => {
                if let Some(f) = &self.callbacks.on_extension_setting {
                    let f = Rc::clone(f);
                    let extension_id = contribution.extension_id.clone();
                    let key = item.key.clone();
                    let checked = *checked;
                    return toggle_row(
                        k,
                        layer,
                        ToggleRowSpec {
                            key: row_key,
                            label: &item.label,
                            hint: item.hint.as_deref(),
                            checked,
                            disabled: false,
                        },
                        Rc::new(move |s: &mut S, v: bool| {
                            f(s, extension_id.clone(), key.clone(), v.to_string());
                        }),
                    );
                }
                toggle_row(
                    k,
                    layer,
                    ToggleRowSpec {
                        key: row_key,
                        label: &item.label,
                        hint: item.hint.as_deref(),
                        checked: *checked,
                        disabled: false,
                    },
                    Rc::new(|_s: &mut S, _v: bool| {}),
                )
            }
            ContributionControl::Select { current, options } => {
                let select_key = format!("{row_key}-select");
                let open_id = format!("{}/{}", contribution.extension_id, item.key);
                let mut select = Select::from_pairs(select_key, options.iter().cloned())
                    .selected(current)
                    .width(160.0)
                    .open(self.state.open_contribution_select.as_deref() == Some(&open_id));
                {
                    let toggle = self.callbacks.on_contribution_toggle.clone();
                    select = select.on_toggle(move |s: &mut S| {
                        if let Some(f) = &toggle {
                            f(s, open_id.clone());
                        }
                    });
                }
                if let Some(f) = &self.callbacks.on_contribution_close {
                    let f = Rc::clone(f);
                    select = select.on_close(move |s: &mut S| f(s));
                }
                if let Some(f) = &self.callbacks.on_extension_setting {
                    let f = Rc::clone(f);
                    let extension_id = contribution.extension_id.clone();
                    let key = item.key.clone();
                    select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                        f(s, extension_id.clone(), key.clone(), value.to_owned());
                    });
                }
                let select_el = select.build(k, layer);
                setting_row(
                    k,
                    layer,
                    format!("{row_key}-row"),
                    &item.label,
                    item.hint.as_deref(),
                    select_el,
                )
            }
            ContributionControl::Number(value) => {
                if let (Some(lens), Some(f)) = (
                    &self.callbacks.contribution_edit,
                    &self.callbacks.on_extension_setting,
                ) {
                    let lens = Rc::clone(lens);
                    let read = Rc::clone(&lens);
                    let f = Rc::clone(f);
                    let edit_ext = contribution.extension_id.clone();
                    let edit_key = item.key.clone();
                    let change_ext = contribution.extension_id.clone();
                    let change_key = item.key.clone();
                    let field = TextField::new(
                        format!("{row_key}-number"),
                        self.state
                            .contribution_edit(&contribution.extension_id, &item.key),
                    )
                    .height(36.0)
                    .width(128.0)
                    .on_edit::<S>(move |s: &mut S| {
                        contribution_edit_at(s, &lens, &edit_ext, &edit_key)
                    })
                    .on_change(move |s: &mut S, _tx| {
                        // `Number(e.target.value)` — the empty string
                        // is 0, a non-number never parses (stays 0 in
                        // React too via NaN passthrough; the string
                        // seam keeps the last parseable value).
                        let text = contribution_edit_at(s, &read, &change_ext, &change_key)
                            .text
                            .clone();
                        let number = text.trim().parse::<f64>().unwrap_or(0.0);
                        f(
                            s,
                            change_ext.clone(),
                            change_key.clone(),
                            format_number(number),
                        );
                    });
                    return setting_row(
                        k,
                        layer,
                        format!("{row_key}-row"),
                        &item.label,
                        item.hint.as_deref(),
                        field.build(self.dark),
                    );
                }
                setting_row(
                    k,
                    layer,
                    format!("{row_key}-row"),
                    &item.label,
                    item.hint.as_deref(),
                    k.base_text(format_number(*value), TEXT_SM),
                )
            }
            ContributionControl::Text(value) => {
                if let (Some(lens), Some(f)) = (
                    &self.callbacks.contribution_edit,
                    &self.callbacks.on_extension_setting,
                ) {
                    let lens = Rc::clone(lens);
                    let read = Rc::clone(&lens);
                    let f = Rc::clone(f);
                    let edit_ext = contribution.extension_id.clone();
                    let edit_key = item.key.clone();
                    let change_ext = contribution.extension_id.clone();
                    let change_key = item.key.clone();
                    let field = TextField::new(
                        format!("{row_key}-text"),
                        self.state
                            .contribution_edit(&contribution.extension_id, &item.key),
                    )
                    .height(36.0)
                    .grow()
                    .min_width(0.0)
                    .on_edit::<S>(move |s: &mut S| {
                        contribution_edit_at(s, &lens, &edit_ext, &edit_key)
                    })
                    .on_change(move |s: &mut S, _tx| {
                        let text = contribution_edit_at(s, &read, &change_ext, &change_key)
                            .text
                            .clone();
                        f(s, change_ext.clone(), change_key.clone(), text);
                    });
                    return setting_row(
                        k,
                        layer,
                        format!("{row_key}-row"),
                        &item.label,
                        item.hint.as_deref(),
                        field.build(self.dark),
                    );
                }
                setting_row(
                    k,
                    layer,
                    format!("{row_key}-row"),
                    &item.label,
                    item.hint.as_deref(),
                    k.base_text(value.clone(), TEXT_SM),
                )
            }
            ContributionControl::Custom(control) => setting_row(
                k,
                layer,
                format!("{row_key}-row"),
                &item.label,
                item.hint.as_deref(),
                control.clone(),
            ),
        }
    }
}

/// `String(Number(v))` — JavaScript's number-to-string (integers
/// without a decimal part).
fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The contribution lens as a fn item (closure literals break the
/// HRTB inference — the `workflow_form::input_edit_at` convention).
/// The key borrows are free: only the state borrow ties the return.
fn contribution_edit_at<'b, S: 'static>(
    s: &'b mut S,
    lens: &Rc<dyn for<'c, 'd> Fn(&'c mut S, &'d str, &'d str) -> &'c mut TextEdit>,
    extension_id: &str,
    key: &str,
) -> &'b mut TextEdit {
    lens(s, extension_id, key)
}
