wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImportPasswordPolicy {
        Required => "required",
        Optional => "optional",
    }
}

fn basename(path: &str) -> &str {
    path.split(|ch| ch == '/' || ch == '\\')
        .last()
        .unwrap_or(path)
}

pub fn import_file_password_policy(path: &str) -> ImportPasswordPolicy {
    let base = basename(path);
    let extension = match base.rfind('.') {
        Some(dot) => base[dot + 1..].to_lowercase(),
        None => String::new(),
    };
    if matches!(
        extension.as_str(),
        "datazenconnection" | "datazenconnections" | "tableplusconnection"
    ) {
        ImportPasswordPolicy::Required
    } else {
        ImportPasswordPolicy::Optional
    }
}

pub fn import_file_display_name(path: &str) -> String {
    basename(path).to_owned()
}

/// One parsed connection from an import file (T7), as the preview list shows
/// it. The full config stays in the host — the preview carries what the user
/// reads before confirming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedConnectionSpec {
    pub name: String,
    pub engine: String,
    pub address: String,
}

/// A parsed import file (T7): the format it was detected as, the connections
/// it carries, what it skipped, and the handle the host stashed the parsed
/// configs under — the confirm asks by handle, so nothing is lost between
/// the preview and the save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPreview {
    pub handle: u64,
    pub format: String,
    pub connections: Vec<ImportedConnectionSpec>,
    pub skipped: Vec<String>,
}

#[cfg(test)]
mod tests;
