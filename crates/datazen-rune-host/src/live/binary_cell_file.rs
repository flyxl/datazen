use std::{fs::File, io::Read, path::Path};

use datazen_ui_api::{NATIVE_BINARY_CELL_EXTENSIONS, NATIVE_BINARY_CELL_FILE_BYTES};

pub(super) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    if !path.is_absolute()
        || !extension.is_some_and(|extension| {
            NATIVE_BINARY_CELL_EXTENSIONS
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(extension))
        })
    {
        return Err("The selected file type is not supported.".into());
    }
    let unavailable = |_| "Could not read the selected binary file.".to_owned();
    let metadata = path.metadata().map_err(unavailable)?;
    if !metadata.is_file() {
        return Err("The selected binary file is unavailable.".into());
    }
    if metadata.len() > NATIVE_BINARY_CELL_FILE_BYTES as u64 {
        return Err("The selected binary file exceeds 16 MiB.".into());
    }
    let file = File::open(path).map_err(unavailable)?;
    if !file.metadata().map_err(unavailable)?.is_file() {
        return Err("The selected binary file is unavailable.".into());
    }
    let mut bytes = Vec::new();
    file.take(NATIVE_BINARY_CELL_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unavailable)?;
    if bytes.len() > NATIVE_BINARY_CELL_FILE_BYTES {
        return Err("The selected binary file exceeds 16 MiB.".into());
    }
    Ok(bytes)
}
