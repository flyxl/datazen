//! Approval step for a single actual Rune Save picker response.
use std::path::Path;

pub(super) fn approved_destination<'a>(
    picked: Option<&'a Path>,
    captured: &[u8],
    still_current: Option<&[u8]>,
) -> Result<Option<&'a Path>, ()> {
    let Some(path) = picked else {
        return Ok(None);
    };
    if still_current != Some(captured) {
        return Ok(None);
    }
    if !datazen_ui_api::is_owned_binary_picker_destination(path)
        || captured.len() > datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES
    {
        return Err(());
    }
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_and_retired_bytes_never_authorize_path_and_only_exact_reply_is_passed() {
        let exact = [0x00, 0xff, 0x80, 0x20];
        let reply = Path::new("/chosen/opaque.bin");
        assert_eq!(approved_destination(None, &exact, Some(&exact)), Ok(None));
        assert_eq!(approved_destination(Some(reply), &exact, None), Ok(None));
        assert_eq!(
            approved_destination(Some(reply), &exact, Some(&[0x00])),
            Ok(None)
        );
        assert_eq!(
            approved_destination(Some(Path::new("relative.bin")), &exact, Some(&exact)),
            Err(())
        );
        assert_eq!(
            approved_destination(Some(Path::new("/folder/../file.bin")), &exact, Some(&exact)),
            Err(())
        );
        for invalid in [
            "/chosen/file.bin/",
            "/chosen/file.bin/.",
            "/chosen/file.bin/..",
            "/chosen//file.bin",
            "//chosen/file.bin",
            "/chosen/file\0.bin",
            "/",
        ] {
            assert_eq!(
                approved_destination(Some(Path::new(invalid)), &exact, Some(&exact)),
                Err(())
            );
        }
        assert_eq!(
            approved_destination(Some(reply), &exact, Some(&exact)),
            Ok(Some(reply))
        );
        assert_eq!(
            approved_destination(Some(reply), &[], Some(&[])),
            Ok(Some(reply))
        );
    }
}
