//! Shared ownership and presentation for the table structure panels.
use crate::support::catalog::TableMatch;
use crate::ui::typography::styled_text;
use crate::{
    state_def::AppState,
    types::{Section, TableView},
    ui::typography,
};
use rune::{
    row,
    tok::{self, type_},
    Color, El,
};

/// The unqualified structure cache is valid here only for the active native
/// session and a uniquely resolved catalog table. Demos and attached/bound
/// inspection have distinct routes and retain their own layout.
pub(super) fn owns_table(state: &AppState, title: &str, panel: TableView) -> bool {
    state.active == Section::Workspace
        && state.table_view == panel
        && state.selected_bound_table().is_none()
        && state.desktop_connection.is_some()
        && state.navigator_value_search_session_generation.is_some()
        && state.connect_loading.is_none()
        && state.grid.has_page()
        && state.grid.table_label() == title
        && state
            .tabs
            .selected_table()
            .is_some_and(|tab| tab.title == title)
        && state
            .desktop_catalog
            .as_ref()
            .is_some_and(|catalog| TableMatch::OnlyRelation.locate(catalog, title).is_some())
}

/// Bound inspection, demos and pending reads share a compact, read-only list.
pub(super) fn read_only(
    theme: tok::Theme,
    section: &str,
    row_name: &str,
    fields: [(&str, f32); 3],
    rows: impl Iterator<Item = [String; 3]>,
) -> El {
    let line = |key: String| crate::ui::layout::full_row(key).h(24.0);
    let cell = |width: f32| row().w(width).h(24.0).px(8.0).center_y();
    let header =
        line(format!("{section}-header"))
            .children(fields.map(|(label, width)| {
                cell(width).child(typography::secondary_label(theme, label))
            }));
    crate::ui::layout::full_column(format!("{section}-list"))
        .radius(8.0)
        .fill(theme.control_off)
        .child(header)
        .children(rows.enumerate().map(|(index, values)| {
            line(format!("{row_name}-row-{index}")).children(
                fields
                    .into_iter()
                    .zip(values)
                    .map(|((_, width), value)| cell(width).child(typography::label(theme, value))),
            )
        }))
}

pub(super) fn summary(key: &str, title: &str, count: String, theme: tok::Theme) -> El {
    crate::ui::layout::full_row(key.to_owned())
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .child(
            typography::label(theme, title.to_owned())
                .min_w(0.0)
                .truncate(),
        )
        .child(
            typography::secondary_label(theme, count)
                .min_w(0.0)
                .truncate(),
        )
}

pub(super) fn empty(key: &str, message: &str, theme: tok::Theme) -> El {
    crate::ui::layout::full_row(key.to_owned())
        .min_h(88.0)
        .px(12.0)
        .center()
        .child(typography::secondary_label(theme, message).wrap())
}

/// Indexes reserve fixed space for flags. Foreign-key cells share all available width.
#[derive(Clone, Copy)]
pub(super) enum Width {
    Flex(f32),
    Fixed(f32),
}
#[derive(Clone, Copy)]
pub(super) struct Field(pub &'static str, pub &'static str, pub Width);

impl Field {
    fn cell(self, key: String, label: String, ink: Color) -> El {
        let item = row().key(key).h_full().px(12.0).center_y().child(
            styled_text(label.clone(), type_::LABEL, ink)
                .min_w(0.0)
                .truncate()
                .help(label),
        );
        match self.2 {
            Width::Flex(weight) => item.grow(weight).min_w(0.0),
            Width::Fixed(width) => item.w(width).min_w(width),
        }
    }

    pub(super) fn heading(self, prefix: &str, theme: tok::Theme) -> El {
        self.cell(
            format!("connected-{prefix}-header-{}", self.0),
            self.1.to_owned(),
            theme.text_secondary,
        )
    }

    pub(super) fn value(self, prefix: &str, index: usize, label: String, theme: tok::Theme) -> El {
        self.cell(
            format!("connected-{prefix}-{}-{index}", self.0),
            label,
            theme.text,
        )
    }
}

pub(super) fn line(key: String, theme: tok::Theme) -> El {
    crate::ui::layout::full_row(key)
        .h(34.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.card_border)
        .border_layout()
}

pub(super) fn header(key: &str, prefix: &str, fields: &[Field], theme: tok::Theme) -> El {
    line(key.to_owned(), theme)
        .fill(theme.bg)
        .children(fields.iter().map(|f| f.heading(prefix, theme)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode, WorkspaceApi};

    #[test]
    fn only_a_single_live_table_can_supply_the_three_connected_panels() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        state.active = Section::Workspace;
        state.open_table_tab("customers").unwrap();
        assert!(state.grid.has_page());
        state.desktop_connection = Some("local".into());
        let schema = SchemaNode {
            name: "public".into(),
            tables: vec!["customers".into()],
            views: vec![],
        };
        let catalog = Catalog {
            databases: vec![DatabaseNode {
                name: "app".into(),
                schemas: vec![schema.clone()],
            }],
        };
        for panel in [
            TableView::Columns,
            TableView::Indexes,
            TableView::ForeignKeys,
        ] {
            state.table_view = panel;
            let owns = |state: &AppState| owns_table(state, "customers", panel);
            state.desktop_catalog = Some(catalog.clone());
            state.navigator_value_search_session_generation = Some(7);
            assert!(owns(&state));
            assert!(!owns_table(&state, "orders", panel));

            let mut ambiguous = catalog.clone();
            ambiguous.databases[0].schemas.push(SchemaNode {
                name: "other".into(),
                ..schema.clone()
            });
            state.desktop_catalog = Some(ambiguous);
            assert!(!owns(&state));

            let mut collision = catalog.clone();
            collision.databases[0].schemas[0]
                .views
                .push("customers".into());
            state.desktop_catalog = Some(collision.clone());
            assert!(!owns(&state));
            collision.databases[0].schemas[0].tables.clear();
            state.desktop_catalog = Some(collision);
            assert!(!owns(&state), "a view alone is not a table");

            state.desktop_catalog = Some(catalog.clone());
            state.navigator_value_search_session_generation = None;
            assert!(!owns(&state));
        }
    }
}
