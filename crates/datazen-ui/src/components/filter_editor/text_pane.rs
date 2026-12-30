use super::*;
use crate::ui::typography::KitText;

type Edit = fn(&mut FilterEditorState) -> &mut rune::TextEdit;

struct TextPane<'a, S> {
    key: &'static str,
    apply_key: &'static str,
    prefix: &'static str,
    placeholder: &'static str,
    hint_key: &'static str,
    hint: String,
    draft: &'a rune::TextEdit,
    edit: Edit,
    on_apply: &'a Option<Rc<dyn Fn(&mut S, String)>>,
    on_submit: Option<Rc<dyn Fn(&mut S, String)>>,
    preview: bool,
}

impl<S: 'static> FilterEditor<'_, S> {
    pub(super) fn any_column_pane(&self, dark: bool) -> El {
        self.text_pane(
            dark,
            TextPane {
                key: "filter-any-column-pane",
                prefix: "any-column",
                apply_key: "any-column-apply",
                placeholder: t("filter.anyColumnPlaceholder"),
                hint_key: "any-column-scope",
                hint: t("filter.anyColumnScope")
                    .replacen(
                        "{searchable}",
                        &self.any_column_searchable_count.to_string(),
                        1,
                    )
                    .replacen("{skipped}", &self.any_column_skipped_count.to_string(), 1),
                draft: &self.state_or_default().any_column_edit,
                edit: |state| &mut state.any_column_edit,
                on_apply: &self.callbacks.on_apply_any_column,
                on_submit: self.callbacks.on_apply_any_column.clone(),
                preview: false,
            },
        )
    }

    pub(super) fn raw_sql_pane(&self, dark: bool) -> El {
        let hint = match (self.raw_preview_only, self.raw_where_context) {
            (true, _) => t("filter.rawPreviewOnly").to_owned(),
            (_, Some(context)) => t("filter.rawQueryContext").replacen("{context}", context, 1),
            _ => t("filter.rawHint").to_owned(),
        };
        self.text_pane(
            dark,
            TextPane {
                key: "filter-raw-sql-pane",
                prefix: "raw-where",
                apply_key: "raw-where-apply",
                placeholder: t("filter.rawPlaceholder"),
                hint_key: "raw-where-hint",
                hint,
                draft: &self.state_or_default().raw_where_edit,
                edit: |state| &mut state.raw_where_edit,
                on_apply: &self.callbacks.on_apply_raw_where,
                on_submit: self
                    .on_submit_raw_preview
                    .clone()
                    .filter(|_| self.raw_preview_only),
                preview: self.raw_preview_only,
            },
        )
    }

    fn text_pane(&self, dark: bool, pane: TextPane<'_, S>) -> El {
        let k = kit(dark);
        let mut body = crate::ui::layout::stack(pane.key, 6.0).items_stretch();
        if let Some(banner) = error_banner("filter-error", self.apply_error, &k) {
            body = body.child(banner);
        }
        let loading = self.loading;
        let edit = pane.edit;
        let mut input =
            crate::ui::field::TextField::standard(format!("{}-input", pane.prefix), pane.draft)
                .placeholder(pane.placeholder)
                .grow()
                .disabled(loading);
        if let Some(host) = self.host.clone() {
            let editing = host.clone();
            input = input.on_edit(move |s: &mut S| edit(editing(s)));
            if let Some(submit) = pane.on_submit {
                input = input.on_submit(move |s: &mut S, _| {
                    // The last keystroke can arrive before the next render.
                    let value = edit(host(s)).text.clone();
                    if !loading && !value.trim().is_empty() {
                        submit(s, value);
                    }
                });
            }
        }
        let apply = pane.on_apply.clone().map(|on_apply| {
            let host = self.host.clone();
            Rc::new(move |s: &mut S| {
                let value = host
                    .as_ref()
                    .map(|host| edit(host(s)).text.clone())
                    .unwrap_or_default();
                on_apply(s, value);
            }) as Rc<dyn Fn(&mut S)>
        });
        let enabled = !loading && !pane.draft.text.trim().is_empty();
        let (key, label) = if pane.preview {
            ("raw-where-preview", t("filter.previewSqlTitle"))
        } else {
            (pane.apply_key, t("filter.apply"))
        };
        let mut button = small_ghost_button(k, key, None, label, !enabled, apply.clone());
        if pane.preview {
            button = button.focusable(enabled).focus_highlight(k.c.hover);
            if let Some(press) = apply.filter(|_| enabled) {
                button = crate::ui::dialog::focused_enter(button, key.into(), move |s, _| press(s));
            }
        }
        let field = crate::ui::layout::aligned_row(format!("{}-field", pane.prefix), 6.0)
            .child(input.build(dark))
            .child(button);
        body.child(field)
            .child(k.muted_text(pane.hint, k.ty.small).key(pane.hint_key))
    }
}
