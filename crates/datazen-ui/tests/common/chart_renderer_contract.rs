use datazen_ui::components::chart::{
    chart_canvas::{ChartConfig, ChartType},
    renderers::{
        area_chart_renderer as area, bar_chart_renderer as bar, line_chart_renderer as line,
        pie_chart_renderer as pie, scatter_chart_renderer as scatter,
    },
};

pub fn renderer_root_key(kind: ChartType) -> &'static str {
    match kind {
        ChartType::Area => area::ROOT_KEY,
        ChartType::Bar => bar::ROOT_KEY,
        ChartType::Line => line::ROOT_KEY,
        ChartType::Pie => pie::ROOT_KEY,
        ChartType::Scatter => scatter::ROOT_KEY,
    }
}

#[allow(dead_code)]
pub fn empty_renderer_has_no_data_marks(config: &ChartConfig) -> bool {
    let hidden = Default::default();
    let seams = area::FormatSeams::default();
    match config.chart_type {
        ChartType::Area => area::area_chart_plan(&[], config, &hidden, true, &seams)
            .series
            .is_empty(),
        ChartType::Bar => bar::bar_chart_plan(&[], config, &hidden, true, &seams)
            .series
            .is_empty(),
        ChartType::Line => line::line_chart_plan(&[], config, &hidden, true, &seams)
            .series
            .is_empty(),
        ChartType::Pie => pie::pie_chart_plan(&[], config, true).slices.is_empty(),
        ChartType::Scatter => scatter::scatter_chart_plan(&[], config, true, &seams)
            .points
            .is_empty(),
    }
}
