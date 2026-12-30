//! Native chart renderers. The Cartesian engines share frame layout,
//! interaction and state while retaining their own geometry and overlays.

pub mod area_chart_renderer;
pub mod bar_chart_renderer;
mod cartesian;
mod export;
pub mod line_chart_renderer;
pub mod pie_chart_renderer;
mod plot;
pub mod scatter_chart_renderer;
mod series;

use std::rc::Rc;

use super::chart_canvas::{ChartRenderer, ChartType};

/// Optional render-only override. Missing/unknown schemes leave the original Kit
/// plan intact. A nonempty set is constructed only from the configurator catalog.
#[derive(Clone)]
struct NamedPalette(Rc<[rune::Color]>);

impl NamedPalette {
    fn lookup(name: &str) -> Option<Self> {
        let (_, swatches) = super::axis_configurator::COLOR_PALETTES
            .iter()
            .find(|(key, _)| *key == name)?;
        let colors = swatches
            .iter()
            .map(|hex| rune::color::hex(hex))
            .collect::<Option<Vec<_>>>()?;
        (!colors.is_empty()).then(|| Self(colors.into()))
    }

    fn at(&self, slot: usize) -> rune::Color {
        self.0[slot % self.0.len()]
    }
}

/// Keep each engine's interaction state across immediate-mode view rebuilds.
#[derive(Clone, Default)]
pub(crate) struct NativeChartRenderers {
    area: area_chart_renderer::AreaChartRenderer,
    bar: bar_chart_renderer::BarChartRenderer,
    line: line_chart_renderer::LineChartRenderer,
    pie: pie_chart_renderer::PieChartRenderer,
    scatter: scatter_chart_renderer::ScatterChartRenderer,
}

pub(crate) type RendererCache<K> = std::cell::RefCell<Option<(K, NativeChartRenderers)>>;

impl NativeChartRenderers {
    /// Renderer interactions belong to one result or workflow step at a time.
    pub(crate) fn retained<K: Eq>(
        cache: &RendererCache<K>,
        key: K,
        create: impl FnOnce() -> Self,
    ) -> Self {
        let mut current = cache.borrow_mut();
        if let Some((_, renderers)) = current.as_ref().filter(|(owner, _)| owner == &key) {
            return renderers.clone();
        }
        let renderers = create();
        *current = Some((key, renderers.clone()));
        renderers
    }

    pub(crate) fn with_local_clock(mut self) -> Self {
        let clock = Rc::new(crate::support::chart_format::format_epoch_ms);
        self.area = self.area.format_epoch_ms(clock.clone());
        self.line = self.line.format_epoch_ms(clock);
        self
    }

    pub(crate) fn with_named_palette(mut self, name: &str) -> Self {
        let palette = NamedPalette::lookup(name);
        self.area.palette = palette.clone();
        self.bar.palette = palette.clone();
        self.line.palette = palette.clone();
        self.pie.palette = palette.clone();
        self.scatter.palette = palette;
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

#[cfg(test)]
mod named_palette_tests {
    use super::*;

    #[test]
    fn exact_schemes_wrap_by_own_length_only_when_enabled() {
        let plain = NativeChartRenderers::default();
        assert!(
            plain.area.palette.is_none()
                && plain.bar.palette.is_none()
                && plain.line.palette.is_none()
                && plain.pie.palette.is_none()
                && plain.scatter.palette.is_none()
        );
        for (scheme, first, second) in [
            ("warm", "#f97316", "#ef4444"),
            ("ocean", "#0ea5e9", "#0284c7"),
        ] {
            let engines = plain.clone().with_named_palette(scheme);
            for palette in [
                engines.area.palette,
                engines.bar.palette,
                engines.line.palette,
                engines.pie.palette,
                engines.scatter.palette,
            ] {
                let palette = palette.expect("each engine receives the named palette");
                assert_eq!(palette.at(0), rune::color::hex(first).unwrap());
                assert_eq!(palette.at(1), rune::color::hex(second).unwrap());
                assert_eq!(palette.at(8), palette.at(0));
            }
        }
        assert!(NamedPalette::lookup("not-in-catalog").is_none());
    }
}
