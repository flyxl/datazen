use super::*;

impl<'a, S: 'static> SettingsContent<'a, S> {
    pub(super) fn section_stack(k: &Kit, id: &str, title: &str) -> El {
        use crate::views::settings::settings_ui::plain_title;
        layout::stack(format!("settings-section-{id}"), 20.0).child(plain_title(
            k,
            format!("settings-{id}-title"),
            title,
        ))
    }

    pub(super) fn edit_field(
        &self,
        field: TextField<'_>,
        lens: impl Fn(&mut S) -> &mut TextEdit + Clone + 'static,
        decode: impl Fn(&str) -> Option<SettingsField> + 'static,
    ) -> El {
        let mut field = field.on_edit::<S>(lens.clone());
        if let Some(update) = self.callbacks.on_update_field.clone() {
            field = field.on_change(move |state: &mut S, _| {
                if let Some(value) = decode(&lens(state).text) {
                    update(state, value);
                }
            });
        }
        field.build(self.dark)
    }

    pub(super) fn field_toggle(
        &self,
        kit: &Kit,
        layer: &mut Vec<El>,
        spec: ToggleRowSpec<'_>,
        field: fn(bool) -> SettingsField,
    ) -> El {
        let update = self.callbacks.on_update_field.clone();
        toggle_row(
            kit,
            layer,
            spec,
            Rc::new(move |state: &mut S, checked| {
                if let Some(update) = &update {
                    update(state, field(checked));
                }
            }),
        )
    }

    pub(super) fn field_select(
        &self,
        select: Select,
        which: SettingsSelect,
        decode: fn(&str) -> Option<SettingsField>,
    ) -> Select {
        let toggle = self.callbacks.on_select_toggle.clone();
        let close = self.callbacks.on_select_close.clone();
        let select = select
            .open(self.state.open_select == Some(which))
            .on_toggle(move |state: &mut S| {
                if let Some(toggle) = &toggle {
                    toggle(state, which);
                }
            })
            .on_close(move |state: &mut S| {
                if let Some(close) = &close {
                    close(state);
                }
            });
        let Some(update) = self.callbacks.on_update_field.clone() else {
            return select;
        };
        select.on_choose(move |state: &mut S, value, _| {
            if let Some(field) = decode(value) {
                update(state, field);
            }
        })
    }
}
