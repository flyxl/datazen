//! Native ER export. The OS picker runs first. A bounded synchronous commit
//! after its callback avoids a worker queue where the graph can become stale.
use crate::{
    graph_canvas::{
        svg_scene::{self, ExportFormat},
        GraphDecorations, GraphPalette, GraphView,
    },
    i18n::t,
    types::Section,
    AppState,
};
use datazen_ui_api::{native_navigator_objects::Attachment, NativeErExportFormat as Format};
use rune::{icon, row, text, tok, El, FileDialogOptions, Tx};
use std::{path::Path, rc::Rc};

#[derive(Default)]
pub(crate) struct State {
    nonce: u64,
    choosing: bool,
    status: Option<(&'static str, &'static str)>,
}
impl State {
    pub(crate) fn clear(&mut self) {
        self.nonce = self.nonce.wrapping_add(1);
        self.choosing = false;
        self.status = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner {
    epoch: u64,
    database: String,
    schema: String,
    attachment: Attachment,
    prediction: Option<datazen_ui_api::NativeFkPrediction>,
}
impl Owner {
    fn capture(s: &AppState) -> Option<Self> {
        if s.active != Section::Workspace
            || super::super::query_selected(s)
            || s.connect_loading.is_some()
            || s.er_auto_fit_pending
            || !s.desktop.supports_native_er_export()
        {
            return None;
        }
        let (database, schema) = s.er_schema.clone()?;
        let attachment = s.desktop.native_navigator_objects_attachment()?;
        let owns_database = attachment.default_database.as_deref() == Some(database.as_str())
            || attachment.object_databases.contains(&database);
        if s.desktop_connection.as_ref() != Some(&attachment.connection) || !owns_database {
            return None;
        }
        Some(Self {
            epoch: s.er_graph_epoch,
            database,
            schema,
            attachment,
            prediction: super::metadata::prediction(s).map(|(preference, _)| preference),
        })
    }
}

struct Snapshot {
    owner: Owner,
    graph: GraphView,
    palette: GraphPalette,
    decor: GraphDecorations,
    size: [f32; 2],
    search: String,
}
impl Snapshot {
    fn current(&self, s: &AppState) -> bool {
        if Owner::capture(s).as_ref() != Some(&self.owner)
            || s.er_graph_interaction.size() != self.size
            || s.er_search.text.as_str() != self.search.as_str()
        {
            return false;
        }
        let super::diagram::Diagram {
            graph: live,
            ready,
            routes,
            ..
        } = super::diagram::er_graph(
            s,
            &self.owner.database,
            &self.owner.schema,
            &mut super::frame_timing::FrameTiming::default(),
        );
        ready
            && live == self.graph
            && self.decor.edge_routes.as_deref() == Some(&routes)
            && live.nodes.iter().all(|node| {
                super::metadata::table(s, &node.id)
                    .ok()
                    .flatten()
                    .is_some_and(|structure| {
                        node.columns.iter().all(|column| {
                            let anchor = crate::graph_canvas::GraphAnchor {
                                node: node.id.clone(),
                                column: Some(column.id.clone()),
                            };
                            let old = self.decor.badges.get(&anchor);
                            let had_badge = |label: &str| {
                                old.is_some_and(|v| v.iter().any(|badge| badge.label == label))
                            };
                            had_badge("PK") == structure.primary_keys.contains(&column.id)
                                && had_badge("FK")
                                    == structure
                                        .foreign_keys
                                        .iter()
                                        .any(|fk| fk.columns.contains(&column.id))
                        })
                    })
            })
    }
}

fn basename(database: &str, format: Format) -> String {
    let clean: String = database
        .chars()
        .take(64)
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "er-diagram-{}.{}",
        if clean.is_empty() { "schema" } else { &clean },
        format.extension()
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Decision<'a> {
    Cancelled,
    Refused,
    Save(&'a Path),
}
fn destination(current: bool, path: Option<&Path>, format: Format) -> Decision<'_> {
    let Some(path) = path else {
        return Decision::Cancelled;
    };
    if !current || !format.allows_destination(path) {
        return Decision::Refused;
    }
    Decision::Save(path)
}

pub(crate) fn controls(
    s: &AppState,
    graph: &GraphView,
    palette: GraphPalette,
    decor: &GraphDecorations,
    ready: bool,
    theme: tok::Theme,
) -> Option<El> {
    let owner = Owner::capture(s)?;
    let size = s.er_graph_interaction.size();
    if !ready
        || graph.owner != owner.epoch
        || size.iter().any(|n| !n.is_finite() || *n <= 0.0)
        || !graph
            .nodes
            .iter()
            .all(|node| super::metadata::table(s, &node.id).ok().flatten().is_some())
    {
        return None;
    }
    let snapshot = Rc::new(Snapshot {
        owner,
        graph: graph.clone(),
        palette,
        decor: decor.clone(),
        size,
        search: s.er_search.text.to_string(),
    });
    let button = |format: Format, key: &'static str, title: &'static str| {
        let snap = snapshot.clone();
        let title: &'static str = t(title);
        let short = match format {
            Format::Png => "PNG",
            Format::Svg => "SVG",
        };
        let mut element = row()
            .key(key)
            .h(26.0)
            .px(7.0)
            .gap(4.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .role("button")
            .label(title)
            .help(title)
            .child(
                icon(&crate::icons::ICON_DOWNLOAD, 13.0)
                    .color(theme.text)
                    .a11y_hidden(),
            )
            .child(crate::ui::typography::label(theme, short));
        if !s.er_native_export.choosing {
            let activate = move |s: &mut AppState, tx: &mut Tx| {
                if !s.er_native_export.choosing && snap.current(s) {
                    choose(s, tx, snap.clone(), format, key, title);
                }
            };
            element = crate::ui::dialog::on_activate(
                element.focusable(true).focus_highlight(theme.control_off),
                key.to_owned(),
                activate,
            );
        }
        element
    };
    Some(
        crate::ui::layout::control_group("er-export-controls", 2.0)
            .child(button(Format::Png, "er-export-png", "erDiagram.exportPng"))
            .child(button(Format::Svg, "er-export-svg", "erDiagram.exportSvg")),
    )
}

pub(crate) fn status(s: &AppState, theme: tok::Theme) -> Option<El> {
    Owner::capture(s)?;
    let (key, label) = s.er_native_export.status?;
    Some(
        row()
            .key("er-export-status")
            .pin(None, Some(49.0), Some(12.0), None)
            .h(26.0)
            .px(8.0)
            .radius(6.0)
            .fill(theme.card)
            .center_y()
            .child(
                text(if key == "er-export-saved" {
                    t(label)
                } else {
                    label
                })
                .key(key)
                .role("status")
                .font(tok::type_::LABEL)
                .color(theme.text_secondary),
            ),
    )
}

fn choose(
    s: &mut AppState,
    tx: &mut Tx,
    snap: Rc<Snapshot>,
    format: Format,
    key: &'static str,
    title: &'static str,
) {
    let state = &mut s.er_native_export;
    state.clear();
    let nonce = state.nonce;
    state.choosing = true;
    let picker = FileDialogOptions {
        title: title.into(),
        file_name: Some(basename(&snap.owner.database, format)),
        ..Default::default()
    }
    .filter(format.extension().to_uppercase(), &[format.extension()]);
    tx.save_file(picker, move |s: &mut AppState, result, tx| {
        if s.er_native_export.nonce != nonce || !s.er_native_export.choosing {
            return;
        }
        s.er_native_export.choosing = false;
        if Owner::capture(s).as_ref() != Some(&snap.owner) {
            return;
        }
        tx.return_focus(key, true);
        let saved = match result {
            Err(_) => false,
            Ok(path) => match destination(snap.current(s), path.as_deref(), format) {
                Decision::Cancelled => return,
                Decision::Refused => false,
                Decision::Save(path) => {
                    let encoding = match format {
                        Format::Svg => ExportFormat::Svg,
                        Format::Png => ExportFormat::Png,
                    };
                    let encoded = svg_scene::render_viewport_export(
                        &snap.graph,
                        snap.palette,
                        &snap.decor,
                        snap.size,
                        encoding,
                    );
                    encoded.is_ok_and(|bytes| {
                        snap.current(s)
                            && s.desktop
                                .save_native_er_export(&snap.owner.attachment, format, path, &bytes)
                                .is_ok()
                    })
                }
            },
        };
        s.er_native_export.status = Some(if saved {
            ("er-export-saved", "export.success")
        } else {
            (
                "er-export-failed",
                "Could not save the ER diagram. Choose a new writable file.",
            )
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_and_stale_picker_never_produce_a_save_intent() {
        let good = if cfg!(windows) {
            Path::new(r"C:\temp\synthetic.svg")
        } else {
            Path::new("/tmp/synthetic.svg")
        };
        assert_eq!(destination(true, None, Format::Svg), Decision::Cancelled);
        assert_eq!(
            destination(false, Some(good), Format::Svg),
            Decision::Refused
        );
        assert_eq!(
            destination(true, Some(good), Format::Png),
            Decision::Refused
        );
        assert_eq!(
            destination(true, Some(Path::new("relative.svg")), Format::Svg),
            Decision::Refused
        );
        assert_eq!(
            destination(true, Some(good), Format::Svg),
            Decision::Save(good)
        );
    }
    #[test]
    fn default_name_never_contains_a_path_or_changes_the_extension() {
        assert_eq!(
            basename("../仓库 / prod", Format::Png),
            "er-diagram-___仓库___prod.png"
        );
        assert_eq!(basename("", Format::Svg), "er-diagram-schema.svg");
    }
}
