//! Optional per-view ER projection timing. The Rune runtime's frame CPU
//! includes more than these view-construction stages (layout, paint and
//! tracing); these timings intentionally do not claim presented latency.
#[derive(Clone, Copy)]
pub(super) enum Phase {
    CatalogDto,
    LayoutRoutes,
    Captions,
    Decoration,
    CanvasEl,
    ShellEl,
}

#[derive(Default)]
pub(super) struct FrameTiming {
    #[cfg(not(target_arch = "wasm32"))]
    sample: Option<Sample>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Sample {
    last: std::time::Instant,
    elapsed_us: [u128; 6],
}

impl FrameTiming {
    pub(super) fn begin() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *ENABLED.get_or_init(|| {
                std::env::var_os("DATAZEN_ER_FRAME_TIMING").as_deref()
                    == Some(std::ffi::OsStr::new("1"))
            }) {
                return Self {
                    sample: Some(Sample {
                        last: std::time::Instant::now(),
                        elapsed_us: [0; 6],
                    }),
                };
            }
        }
        Self::default()
    }

    pub(super) fn checkpoint(&mut self, phase: Phase) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(sample) = self.sample.as_mut() {
            let now = std::time::Instant::now();
            sample.elapsed_us[phase as usize] = (now - sample.last).as_micros();
            sample.last = now;
        }
        let _ = phase;
    }

    pub(super) fn finish(self, epoch: u64, tables: usize, nodes: usize, edges: usize, ready: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(sample) = self.sample {
            let _ = write_sample(
                std::io::stderr().lock(),
                epoch,
                tables,
                nodes,
                edges,
                ready,
                sample.elapsed_us,
            );
        }
        // Also keep these values used on WASM, where the entire observer is
        // disabled and no clock or stdout/stderr access is performed.
        let _ = (epoch, tables, nodes, edges, ready);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_sample(
    mut out: impl std::io::Write,
    epoch: u64,
    tables: usize,
    nodes: usize,
    edges: usize,
    ready: bool,
    [catalog, layout, captions, decoration, canvas, shell]: [u128; 6],
) -> std::io::Result<()> {
    writeln!(
        out,
        "datazen-er-frame-timing epoch={epoch} tables={tables} nodes={nodes} edges={edges} ready={} catalog_dto_us={catalog} layout_routes_us={layout} captions_us={captions} decoration_us={decoration} canvas_el_us={canvas} shell_el_us={shell}",
        u8::from(ready),
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
