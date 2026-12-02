use std::path::Path;

const TOO_LARGE: &str = "The chart is too large to export.";
const INVALID: &str = "The chart could not be prepared for export.";

pub(super) fn save(svg: &str, png: bool, destination: &Path) -> Result<(), String> {
    let extension = if png { "png" } else { "svg" };
    if !destination.is_absolute()
        || !destination
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
    {
        return Err(format!("Choose a new .{extension} file."));
    }
    if svg.len() > 16 * 1024 * 1024 {
        return Err(TOO_LARGE.into());
    }
    let options = resvg::usvg::Options::default();
    let chart = resvg::usvg::Tree::from_str(svg, &options).map_err(|_| INVALID)?;
    let size = chart.size().to_int_size();
    if size.width() > 2048
        || size.height() > 4096
        || u64::from(size.width()) * u64::from(size.height()) > 8_388_608
    {
        return Err(TOO_LARGE.into());
    }
    let bytes = if png {
        let mut pixels =
            resvg::tiny_skia::Pixmap::new(size.width(), size.height()).ok_or(INVALID)?;
        resvg::render(
            &chart,
            resvg::tiny_skia::Transform::identity(),
            &mut pixels.as_mut(),
        );
        pixels.encode_png().map_err(|_| INVALID)?
    } else {
        svg.as_bytes().to_vec()
    };
    crate::jobs::save_new_bytes(destination, &bytes)
        .map_err(|_| format!("Could not save the chart. Choose a new writable .{extension} file."))
}
