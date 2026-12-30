use super::*;
use crate::ui::layout;
use crate::ui::typography::KitText;

impl<'a, S: 'static> SettingsContent<'a, S> {
    /// The appearance section: the child slot + the appearance
    /// contributions.
    pub(super) fn appearance_section_body(&mut self, k: &Kit, layer: &mut Vec<El>) -> El {
        layout::stack("settings-section-appearance", 20.0)
            .children(self.section.take())
            .child(self.contributions_block(k, layer, ContributionTarget::Appearance))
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
        let mut groups = self
            .contributions
            .iter()
            .filter(|group| group.target == target)
            .peekable();
        let key = format!("settings-contributions-{target:?}");
        if groups.peek().is_none() {
            return col().key(key);
        }
        layout::stack(key, 24.0)
            .pt(16.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
            .children(groups.map(|group| self.contribution_group(k, layer, group)))
    }

    fn contribution_group(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        contribution: &SettingsContribution,
    ) -> El {
        let key = format!("settings-contrib-{}", contribution.extension_id);
        let mut group = layout::stack(&key, 16.0);
        if let Some(custom) = &contribution.group {
            return group.child(custom.clone());
        }
        if contribution.group_title.is_some() || contribution.group_description.is_some() {
            let title = contribution
                .group_title
                .as_ref()
                .unwrap_or(&contribution.extension_id);
            let mut heading = layout::aligned_row(format!("{key}-title"), 4.0)
                .child(k.base_text(title.clone(), TEXT_SM_SEMIBOLD));
            heading.push_some(contribution.group_description.as_ref(), |description| {
                crate::views::settings::setting_hint::SettingHint::new(
                    format!("{key}-title-hint"),
                    title.clone(),
                    description.clone(),
                )
                .build(k, layer)
            });
            group.push_child(heading);
        }
        let items = contribution
            .items
            .iter()
            .map(|item| self.contribution_item(k, layer, &contribution.extension_id, item));
        group.child(layout::stack(format!("{key}-items"), 12.0).children(items))
    }

    fn contribution_item(
        &self,
        k: &Kit,
        layer: &mut Vec<El>,
        extension: &str,
        item: &ContributionItem,
    ) -> El {
        let row_key = format!("settings-contrib-{extension}-{}", item.key);
        let write = self.callbacks.on_extension_setting.as_ref().map(|f| {
            let f = Rc::clone(f);
            let id = extension.to_owned();
            let key = item.key.clone();
            move |state: &mut S, value: String| f(state, id.clone(), key.clone(), value)
        });
        let control = match &item.control {
            ContributionControl::Boolean(checked) => {
                return toggle_row(
                    k,
                    layer,
                    ToggleRowSpec {
                        key: row_key,
                        label: &item.label,
                        hint: item.hint.as_deref(),
                        checked: *checked,
                        disabled: false,
                    },
                    Rc::new(move |s: &mut S, value: bool| {
                        if let Some(write) = &write {
                            write(s, value.to_string());
                        }
                    }),
                );
            }
            ContributionControl::Select { current, options } => {
                let open_id = format!("{extension}/{}", item.key);
                let toggle = self.callbacks.on_contribution_toggle.clone();
                let mut select =
                    Select::from_pairs(format!("{row_key}-select"), options.iter().cloned())
                        .selected(current)
                        .width(160.0)
                        .open(self.state.open_contribution_select.as_deref() == Some(&open_id))
                        .on_toggle(move |s: &mut S| {
                            if let Some(f) = &toggle {
                                f(s, open_id.clone());
                            }
                        });
                if let Some(close) = self.callbacks.on_contribution_close.clone() {
                    select = select.on_close(move |s: &mut S| close(s));
                }
                if let Some(write) = write {
                    select = select
                        .on_choose(move |s: &mut S, value: &str, _| write(s, value.to_owned()));
                }
                select.build(k, layer)
            }
            ContributionControl::Number(value) => self
                .contribution_input(&row_key, extension, &item.key, true, write)
                .unwrap_or_else(|| k.base_text(format_number(*value), TEXT_SM)),
            ContributionControl::Text(value) => self
                .contribution_input(&row_key, extension, &item.key, false, write)
                .unwrap_or_else(|| k.base_text(value.clone(), TEXT_SM)),
            ContributionControl::Custom(control) => control.clone(),
        };
        setting_row(
            k,
            layer,
            format!("{row_key}-row"),
            &item.label,
            item.hint.as_deref(),
            control,
        )
    }

    // Read and write the same (extension, key) slot on every keystroke.
    // Without both endpoints the caller renders the stored value read-only.
    fn contribution_input(
        &self,
        row: &str,
        extension: &str,
        key: &str,
        numeric: bool,
        write: Option<impl Fn(&mut S, String) + 'static>,
    ) -> Option<El> {
        let write = write?;
        let edit = self.callbacks.contribution_edit.clone()?;
        let read = Rc::clone(&edit);
        let (id, name) = (extension.to_owned(), key.to_owned());
        let (read_id, read_name) = (id.clone(), name.clone());
        let value = self.state.contribution_edit(extension, key);
        let field = if numeric {
            TextField::standard(format!("{row}-number"), value).width(128.0)
        } else {
            TextField::standard(format!("{row}-text"), value)
                .grow()
                .min_width(0.0)
        };
        Some(
            field
                .height(36.0)
                .on_edit::<S>(move |s| edit(s, &id, &name))
                .on_change(move |s: &mut S, _| {
                    let text = &read(s, &read_id, &read_name).text;
                    let value = if numeric {
                        format_number(text.trim().parse::<f64>().unwrap_or(0.0))
                    } else {
                        text.clone()
                    };
                    write(s, value);
                })
                .build(self.dark),
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    struct Scene {
        settings: SettingsContentState,
        writes: Vec<(String, String, String)>,
    }

    fn render(state: &Scene, _: &mut Cx<Scene>) -> El {
        let kit = kit(false);
        let mut layer = Vec::new();
        let content = SettingsContent::<Scene>::new(&state.settings, false, false)
            .on_extension_setting(|s, id, key, text| s.writes.push((id, key, text)))
            .contribution_edit(|s, id, key| s.settings.contribution_edit_mut(id, key));
        let mut root = col().w_full();
        for (id, control) in [
            ("limits", ContributionControl::Number(0.0)),
            ("names", ContributionControl::Text(String::new())),
        ] {
            let item = ContributionItem {
                key: "value".into(),
                label: id.into(),
                hint: None,
                control,
            };
            root.push_child(content.contribution_item(&kit, &mut layer, id, &item));
        }
        root
    }

    #[test]
    fn typing_in_same_named_fields_keeps_extension_slots_and_numeric_conversion_separate() {
        let mut settings = SettingsContentState::new();
        for id in ["limits", "names"] {
            settings.note_contribution(id, "value");
        }
        let mut rt = Runtime::new(
            Scene {
                settings,
                writes: vec![],
            },
            render,
            (650., 400.),
            Env::new(false, 1.0),
        );
        rt.frame(0.);
        for (id, kind, value, expected) in [
            ("limits", "number", "  003.00  ", "3"),
            ("names", "text", "  003.00  ", "  003.00  "),
        ] {
            let (x, y) = rt
                .find(&format!("settings-contrib-{id}-value-{kind}"))
                .unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.);
            rt.paste(value);
            rt.frame(0.);
            assert_eq!(
                rt.state.writes.last(),
                Some(&(id.into(), "value".into(), expected.into()))
            );
            assert_eq!(rt.state.settings.contribution_edit(id, "value").text, value);
        }
        assert_eq!(rt.state.writes.len(), 2);
    }
}
