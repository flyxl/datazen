//! Shared rendering and host job submission for native chart image exports.
use datazen_ui_api::{AdapterJob, NativeChartExportOwner};
use rune::{text, El, FileDialogOptions};
use std::path::PathBuf;

use super::{
    chart_canvas::ChartConfig,
    chart_toolbar::ExportFormat,
    chart_view::{render_config, StatementResult},
    renderers::NativeChartRenderers,
    transform::transform_data,
};
use crate::AppState;

#[derive(Debug)]
pub(crate) enum ChartExportStatus {
    ChoosingFile,
    Saving,
    Saved,
    Failed(String),
}

impl ChartExportStatus {
    pub(crate) fn busy(&self) -> bool {
        matches!(self, Self::ChoosingFile | Self::Saving)
    }
}

impl ChartExportStatus {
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
            text(message)
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .role("status")
                .key(key),
        )
    }
}

pub(crate) fn prepare(
    renderers: &NativeChartRenderers,
    result: &StatementResult,
    config: &ChartConfig,
    split: bool,
    dark: bool,
    size: [f32; 2],
) -> Option<String> {
    let transform = transform_data(result, config);
    let render = render_config(config, &transform.series_keys);
    let configs = if split {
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
    state: &mut AppState,
    owner: NativeChartExportOwner,
    format: ExportFormat,
    svg: String,
    destination: Result<Option<PathBuf>, rune::FileDialogError>,
) -> Option<ChartExportStatus> {
    match destination {
        Ok(Some(destination)) => {
            let started = state.desktop.begin_job(AdapterJob::SaveNativeChart {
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
