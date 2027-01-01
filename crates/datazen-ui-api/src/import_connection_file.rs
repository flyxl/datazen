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

#[cfg(test)]
mod tests;
