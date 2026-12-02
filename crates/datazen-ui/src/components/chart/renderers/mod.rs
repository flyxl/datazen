//! React `components/chart/renderers/` port — the five chart engines, one
//! module per React file at the same path. The engines are the migration
//! tasks the canvas dispatcher (`chart_canvas.rs`) has been waiting on; each
//! lands here and replaces its placeholder through the renderer factory.
//!
//! `AreaChartRenderer.tsx` (T166) is the first: `renderers/area_chart_renderer.rs`.
//! `BarChartRenderer.tsx` (T192) is the second: `renderers/bar_chart_renderer.rs`.
//! `LineChartRenderer.tsx` (T216) is the third: `renderers/line_chart_renderer.rs`.
//! `PieChartRenderer.tsx` (T238) is the fourth: `renderers/pie_chart_renderer.rs`.
//! `ScatterChartRenderer.tsx` (T261) is the fifth: `renderers/scatter_chart_renderer.rs`.

pub mod area_chart_renderer;
pub mod bar_chart_renderer;
pub mod line_chart_renderer;
pub mod pie_chart_renderer;
pub mod scatter_chart_renderer;
mod export;

use std::rc::Rc;

use super::chart_canvas::{ChartRenderer, ChartType};

/// Keep each engine's interaction state across immediate-mode view rebuilds.
#[derive(Clone, Default)]
pub(crate) struct NativeChartRenderers {
    area: area_chart_renderer::AreaChartRenderer,
    bar: bar_chart_renderer::BarChartRenderer,
    line: line_chart_renderer::LineChartRenderer,
    pie: pie_chart_renderer::PieChartRenderer,
    scatter: scatter_chart_renderer::ScatterChartRenderer,
}

impl NativeChartRenderers {
    pub(crate) fn with_local_clock(mut self) -> Self {
        let clock = Rc::new(crate::support::chart_format::format_epoch_ms);
        self.area = self.area.format_epoch_ms(clock.clone());
        self.line = self.line.format_epoch_ms(clock);
        self
    }

    pub(crate) fn renderer<S: 'static>(&self, kind: ChartType) -> Box<dyn ChartRenderer<S>> {
        match kind {
            ChartType::Area => Box::new(self.area.clone()),
            ChartType::Bar => Box::new(self.bar.clone()),
            ChartType::Line => Box::new(self.line.clone()),
            ChartType::Pie => Box::new(self.pie.clone()),
            ChartType::Scatter => Box::new(self.scatter.clone()),
        }
    }
}
