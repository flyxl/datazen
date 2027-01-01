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
