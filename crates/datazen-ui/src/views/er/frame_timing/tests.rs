use super::*;

#[test]
fn sample_has_only_numeric_scope_and_stage_fields() {
    let mut out = Vec::new();
    write_sample(&mut out, 7, 200, 200, 238, true, [11, 22, 33, 44, 55, 66]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "datazen-er-frame-timing epoch=7 tables=200 nodes=200 edges=238 ready=1 catalog_dto_us=11 layout_routes_us=22 captions_us=33 decoration_us=44 canvas_el_us=55 shell_el_us=66\n"
    );
}

#[test]
fn default_observer_remains_disabled_after_checkpoints() {
    let mut probe = FrameTiming::default();
    for phase in [
        Phase::CatalogDto,
        Phase::LayoutRoutes,
        Phase::Captions,
        Phase::Decoration,
        Phase::CanvasEl,
        Phase::ShellEl,
    ] {
        probe.checkpoint(phase);
    }
    assert!(probe.sample.is_none());
    probe.finish(7, 200, 200, 238, true);
}

#[test]
fn begin_obeys_the_explicit_process_opt_in() {
    let observer = FrameTiming::begin();
    assert_eq!(
        observer.sample.is_some(),
        std::env::var_os("DATAZEN_ER_FRAME_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")),
    );
}
