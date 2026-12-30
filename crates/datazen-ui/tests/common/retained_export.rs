use datazen_ui::platform::export_format::ProvidedColumn;
use std::io::Read;

/// Read one file out of the emitted XLSX zip container.
pub(super) fn xlsx_entry(bytes: &[u8], name: &str) -> String {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("emitted xlsx is a zip");
    let mut file = archive.by_name(name).expect("xlsx entry exists");
    let mut text = String::new();
    file.read_to_string(&mut text).expect("xlsx entry is text");
    text
}

pub(super) fn cols(names: &[&str]) -> Vec<ProvidedColumn> {
    names
        .iter()
        .map(|name| ProvidedColumn {
            name: (*name).to_owned(),
        })
        .collect()
}
