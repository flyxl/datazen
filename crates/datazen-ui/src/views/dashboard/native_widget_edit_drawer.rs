//! Report editing uses the same geometry and field order as the Add drawer.
use super::{Draft, PresentationDraft, CANCEL};
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{dialog::focused_enter, field::TextField},
};
use datazen_ui_api::{
    dashboard_types::RefreshMode,
    native_dashboard_widget_edit::{EditorDetails, EditorSource},
    native_dashboard_workflow_widget::ProjectionDisplay as Display,
    ChartType,
};
use rune::{col, row, text, El, ScrollSpec, TextStyle, Tx};
use rune_kit::{
    Checkbox, ControlSize, IconButton, IconButtonVariant, Kit, Select, SelectAppearance,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SelectField {
    Display,
    ChartType,
}

const TYPES: [(&str, ChartType); 5] = [
    ("bar", ChartType::Bar),
    ("line", ChartType::Line),
    ("pie", ChartType::Pie),
    ("scatter", ChartType::Scatter),
    ("area", ChartType::Area),
];

pub(super) fn view(
    state: &AppState,
    draft: &Draft,
    serial: u64,
    title_field: El,
    cancel_button: El,
    save_button: El,
    dark: bool,
    k: &Kit,
) -> El {
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.cancel_widget_title_edit(serial, tx);
    let label = t("dashboard.editWidget");
    let close_key = "dashboard-widget-title-close";
    let close = IconButton::new(&crate::icons::ICON_X)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(t("common.close"))
        .on_press_tx(cancel)
        .build(k)
        .key(close_key);
    let mut header = super::super::widget_editor_drawer::drawer_header(
        k,
        label,
        focused_enter(close, close_key.into(), cancel),
    );
    if let Some(error) = draft.failure.or_else(|| {
        draft
            .invalid
            .then_some("dashboard.nativeWidgetTitleInvalid")
    }) {
        header = col().w_full().shrink().child(header).child(
            text(t(error))
                .key("dashboard-widget-edit-error")
                .role("alert")
                .color(k.c.danger.fg)
                .wrap()
                .px(16.0)
                .py(8.0),
        );
    }
    let mut overlays = Vec::new();
    let mut body = col()
        .key("widget-editor-drawer-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .padding(16.0)
        .gap(16.0)
        .child(field(
            k,
            "widget-editor-title",
            t("dashboard.widgetTitle"),
            title_field,
        ))
        .children(
            draft
                .details
                .as_ref()
                .into_iter()
                .flat_map(|details| source_fields(state, &details.source, dark, k)),
        );
    if let Some(details) = &draft.details {
        let refresh = match details.refresh.mode {
            RefreshMode::Manual => "dashboard.refreshMode.manual",
            RefreshMode::OnOpen => "dashboard.refreshMode.onOpen",
            RefreshMode::Interval => "dashboard.refreshMode.interval",
        };
        body = body
            .child(field(
                k,
                "widget-editor-refresh",
                t("dashboard.refreshMode"),
                readonly(k, t(refresh)),
            ))
            .child(
                Checkbox::new(details.enabled)
                    .label(t("dashboard.widgetEnabled"))
                    .disabled(true)
                    .build(k)
                    .key("widget-editor-enabled"),
            );
    }
    if let Some(presentation) = &draft.presentation {
        body = body.children(presentation_fields(
            presentation,
            serial,
            dark,
            k,
            &mut overlays,
        ));
    } else if let Some(details) = &draft.details {
        body = body.children(saved_display_fields(details, k));
    }
    if let Some(details) = &draft.details {
        body = body.child(
            col()
                .key("widget-editor-alert")
                .w_full()
                .padding(12.0)
                .radius(k.radius.md)
                .border(1.0, k.c.border_base)
                .child(
                    Checkbox::new(details.alert.is_some())
                        .label(t("dashboard.alertEnabled"))
                        .disabled(true)
                        .build(k),
                ),
        );
    }
    let footer = super::super::widget_editor_drawer::drawer_footer(
        k,
        focused_enter(cancel_button, CANCEL.into(), cancel),
        save_button,
    );
    let panel = super::super::widget_editor_drawer::drawer_panel(k, header, body, footer)
        .key("dashboard-widget-title-panel")
        .role("dialog")
        .label(label)
        .modal_tx(false, cancel);
    let mut layer = Vec::new();
    super::super::widget_editor_drawer::mount_drawer_shell(&mut layer, panel);
    layer.extend(overlays);
    col()
        .key("dashboard-widget-title-drawer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .children(layer)
}

fn field(k: &Kit, key: &str, label: &str, control: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(4.0)
        .child(
            text(label)
                .key(format!("{key}-label"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        )
        .child(control)
}

fn readonly(k: &Kit, value: &str) -> El {
    row()
        .w_full()
        .h(36.0)
        .center_y()
        .px(8.0)
        .radius(k.radius.md)
        .border(1.0, k.c.border_base)
        .fill(k.c.surface_weak)
        .child(
            text(value)
                .font(k.ty.text_small)
                .color(k.c.text_base)
                .min_w(0.0)
                .truncate(),
        )
}

fn source_fields(state: &AppState, source: &EditorSource, dark: bool, k: &Kit) -> Vec<El> {
    match source {
        EditorSource::Workflow { name } => vec![field(
            k,
            "widget-editor-workflow",
            t("dashboard.workflowSource"),
            readonly(k, name),
        )],
        EditorSource::Sql(datazen_ui_api::native_dashboard_widget_edit::SqlSource {
            connection_id,
            database,
            sql,
        }) => {
            let connection = state
                .desktop_connections
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|profile| &profile.id == connection_id)
                .map_or(connection_id.as_str(), |profile| profile.name.as_str());
            let theme = state.sql_syntax_theme();
            let palette = crate::sql_editor::SyntaxPalette::live(theme, dark);
            let document = rune::TextEdit::new(sql.clone());
            let code = rune_kit::CodeEditor::new(&document)
                .language("sql")
                .label(t("dashboard.sql"))
                .plain()
                .height(158.0)
                .wrap(true)
                .read_only(true)
                .highlight_spans(move |sql| crate::sql_editor::highlight_with_palette(sql, palette))
                .highlight_key((theme.id(), dark))
                .build(k)
                .key("dashboard-sql-editor");
            let mut result = vec![field(
                k,
                "widget-editor-connection",
                t("dashboard.connection"),
                readonly(k, connection),
            )];
            if let Some(database) = database {
                result.push(field(
                    k,
                    "widget-editor-database",
                    t("dashboard.reportDatabase"),
                    readonly(k, database),
                ));
            }
            let sql_box = col()
                .w_full()
                .h(160.0)
                .radius(k.radius.md)
                .border(1.0, k.c.border_base)
                .fill(k.c.page)
                .clip_soft(0.0)
                .child(code);
            result.push(field(
                k,
                "widget-editor-sql",
                t("dashboard.widgetEditSqlReadOnly"),
                sql_box,
            ));
            result
        }
    }
}

fn saved_display_fields(details: &EditorDetails, k: &Kit) -> Vec<El> {
    use datazen_ui_api::dashboard_types::ViewMode;
    let mode = t(match details.view_mode {
        ViewMode::Chart => "dashboard.viewChart",
        ViewMode::Table => "dashboard.viewTable",
    });
    let mut fields = vec![field(
        k,
        "widget-editor-view-mode",
        t("dashboard.defaultView"),
        readonly(k, mode),
    )];
    if let Some(config) = details
        .chart_config
        .as_ref()
        .filter(|_| details.view_mode == ViewMode::Chart)
    {
        let kind = TYPES
            .iter()
            .find(|(_, kind)| *kind == config.chart_type)
            .map_or("bar", |(name, _)| name);
        fields.push(field(
            k,
            "widget-editor-chart-type",
            t("dashboard.chartType"),
            readonly(k, kind),
        ));
        fields.push(field(
            k,
            "widget-editor-y-axis",
            t("dashboard.yAxis"),
            readonly(k, &config.y_axes.join(", ")),
        ));
    }
    fields
}

fn presentation_fields(
    p: &PresentationDraft,
    serial: u64,
    dark: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) -> Vec<El> {
    let display_labels = [t("dashboard.viewChart"), t("dashboard.viewTable")];
    let display_values = ["chart", "table"];
    let selected = display_labels[usize::from(p.display == Display::Table)];
    let mode = select(
        p,
        serial,
        SelectField::Display,
        "dashboard-display-mode",
        &display_labels,
        &display_values,
        selected,
        t("dashboard.defaultView"),
        k,
        layer,
        |p, chosen| {
            p.display = if chosen == "table" {
                Display::Table
            } else {
                Display::Chart
            };
        },
    );
    let mut fields = vec![field(
        k,
        "widget-editor-view-mode",
        t("dashboard.defaultView"),
        mode,
    )];
    if p.display == Display::Table {
        return fields;
    }
    let kinds = TYPES.map(|(name, _)| name);
    let selected = TYPES
        .iter()
        .find(|(_, kind)| *kind == p.config.chart_type)
        .map_or("bar", |(name, _)| name);
    let kind = select(
        p,
        serial,
        SelectField::ChartType,
        "widget-editor-chart-type-select",
        &kinds,
        &kinds,
        selected,
        t("dashboard.chartType"),
        k,
        layer,
        |p, value| {
            if let Some((_, kind)) = TYPES.iter().find(|(name, _)| *name == value) {
                p.config.chart_type = *kind;
            }
        },
    );
    fields.push(field(
        k,
        "widget-editor-chart-type",
        t("dashboard.chartType"),
        kind,
    ));
    let generation = p.generation;
    let axes = TextField::new("widget-editor-y-axes-input", &p.y_axes)
        .label(t("dashboard.yAxis"))
        .height(36.0)
        .w_full()
        .text_style(TextStyle::new(12.0, 400.0).mono())
        .on_edit(|s: &mut AppState| {
            &mut s
                .native_dashboard_selection
                .widget_edit
                .draft
                .as_mut()
                .and_then(|draft| draft.presentation.as_mut())
                .expect("mounted chart settings")
                .y_axes
        })
        .on_change(move |s: &mut AppState, _| {
            if let Some(p) = current(s, serial, generation) {
                p.config.y_axes = p
                    .y_axes
                    .text
                    .split(',')
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        })
        .build(dark);
    fields.push(field(k, "widget-editor-y-axis", t("dashboard.yAxis"), axes));
    if !p.can_save() {
        fields.push(
            text(t("dashboard.displayInvalidAxes"))
                .color(k.c.danger.fg)
                .wrap()
                .role("alert"),
        );
    }
    fields
}

fn current(s: &mut AppState, serial: u64, generation: u64) -> Option<&mut PresentationDraft> {
    let edit = &mut s.native_dashboard_selection.widget_edit;
    if edit.serial != serial {
        return None;
    }
    edit.draft
        .as_mut()?
        .presentation
        .as_mut()
        .filter(|p| p.generation == generation)
}

#[allow(clippy::too_many_arguments)]
fn select(
    p: &PresentationDraft,
    serial: u64,
    field: SelectField,
    key: &str,
    labels: &[&str],
    values: &[&str],
    selected: &str,
    label: &str,
    k: &Kit,
    layer: &mut Vec<El>,
    apply: fn(&mut PresentationDraft, &str),
) -> El {
    let generation = p.generation;
    let options: Vec<_> = labels
        .iter()
        .zip(values)
        .map(|(label, value)| (label.to_string(), value.to_string()))
        .collect();
    Select::new(key, labels)
        .current(Some(selected))
        .label(label)
        .appearance(SelectAppearance::Field)
        .fill()
        .open(p.open == Some(field))
        .on_toggle(move |s: &mut AppState| {
            if let Some(p) = current(s, serial, generation) {
                p.open = (p.open != Some(field)).then_some(field);
            }
        })
        .on_close(move |s: &mut AppState| {
            if let Some(p) = current(s, serial, generation).filter(|p| p.open == Some(field)) {
                p.open = None;
            }
        })
        .on_choose(move |s: &mut AppState, value, _| {
            if let Some(p) = current(s, serial, generation).filter(|p| p.open == Some(field)) {
                if let Some((_, selected)) = options.iter().find(|(label, _)| label == value) {
                    apply(p, selected);
                }
                p.open = None;
                p.generation = p.generation.saturating_add(1);
            }
        })
        .build(k, layer)
}
