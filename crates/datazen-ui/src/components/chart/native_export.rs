//! Shared rendering and host job submission for native chart image exports.
use crate::ui::typography::KitText;
use datazen_ui_api::{AdapterJob, NativeChartExportOwner};
use rune::{El, FileDialogOptions};
use std::path::PathBuf;

use super::{
    chart_canvas::ChartConfig,
    chart_toolbar::ExportFormat,
    chart_view::{render_config, StatementResult},
    renderers::NativeChartRenderers,
    transform::transform_data,
};
use std::rc::Rc;

#[derive(Debug)]
pub(crate) enum ChartExportStatus {
    ChoosingFile,
    Saving,
    Saved,
    Failed(String),
}

impl ChartExportStatus {
    pub(crate) fn prepared(image: &Option<String>) -> Self {
        if image.is_some() {
            Self::ChoosingFile
        } else {
            Self::Failed("The chart could not be prepared for export.".into())
        }
    }

    pub(crate) fn busy(&self) -> bool {
        matches!(self, Self::ChoosingFile | Self::Saving)
    }

    pub(crate) fn message(&self) -> Option<(&'static str, String)> {
        Some(match self {
            ChartExportStatus::ChoosingFile => return None,
            ChartExportStatus::Saving => (
                "chart-export-saving",
                crate::i18n::t("export.exporting").to_owned(),
            ),
            ChartExportStatus::Saved => (
                "chart-export-saved",
                crate::i18n::t("export.success").to_owned(),
            ),
            ChartExportStatus::Failed(error) => ("chart-export-error", error.clone()),
        })
    }

    pub(crate) fn view(&self, dark: bool) -> Option<El> {
        let (key, message) = self.message()?;
        let kit = crate::ui::kit::kit(dark);
        Some(
            kit.muted_text(message, kit.ty.text_xsmall)
                .role("status")
                .key(key),
        )
    }
}

/// Bind the export action to the rendered data, without cloning every cell on each frame.
pub(crate) fn snapshot(
    renderers: &NativeChartRenderers,
    result: &Rc<StatementResult>,
    config: &ChartConfig,
    split: bool,
    expanded: bool,
    dark: bool,
) -> impl Fn() -> Option<String> + 'static {
    use super::chart_view::{AREA_KEY, OVERLAY_AREA_KEY};
    let size = rune::memo::layout_size(if expanded { OVERLAY_AREA_KEY } else { AREA_KEY });
    let renderers = renderers.clone();
    let result = Rc::clone(result);
    let config = config.clone();
    move || {
        let size = size?;
        let transform = transform_data(&result, &config);
        let render = render_config(&config, &transform.series_keys);
        let configs = if split && !expanded {
            config
                .y_axes
                .iter()
                .map(|key| ChartConfig {
                    y_axes: vec![key.clone()],
                    ..render.clone()
                })
                .collect()
        } else {
            vec![render]
        };
        renderers
            .export_svg(&configs, &transform.data, dark, size)
            .filter(|svg| svg.len() <= 16 * 1024 * 1024)
    }
}

pub(crate) fn save_destination(format: ExportFormat) -> FileDialogOptions {
    let extension = if format == ExportFormat::Png {
        "png"
    } else {
        "svg"
    };
    let name = format!(
        "chart-{}.{extension}",
        chrono::Utc::now().timestamp_millis()
    );
    FileDialogOptions {
        title: crate::i18n::t("export.export").into(),
        file_name: Some(name),
        ..Default::default()
    }
    .filter(format.menu_label(), &[extension])
}

pub(crate) fn settle(
    desktop: &mut dyn datazen_ui_api::DesktopAdapter,
    owner: NativeChartExportOwner,
    format: ExportFormat,
    svg: String,
    destination: Result<Option<PathBuf>, rune::FileDialogError>,
) -> Option<ChartExportStatus> {
    match destination {
        Ok(Some(destination)) => {
            let started = desktop.begin_job(AdapterJob::SaveNativeChart {
                owner,
                png: format == ExportFormat::Png,
                svg,
                destination,
            });
            Some(if started {
                ChartExportStatus::Saving
            } else {
                ChartExportStatus::Failed("The chart export did not start.".into())
            })
        }
        Ok(None) => None,
        Err(_) => Some(ChartExportStatus::Failed(
            "The file picker was unavailable.".into(),
        )),
    }
}
