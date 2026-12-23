//! Native AI context-directory listing and bounded reads.
//!
//! UI-facing entries and AI request paths are always relative to the
//! configured context directory. Reads re-canonicalize every selected path
//! and reject paths that escape that directory.

use std::path::{Component, Path, PathBuf};

use datazen_ui_api::ContextEntry;

const ALLOWED_EXTENSIONS: &[&str] = &[
    "txt", "md", "sql", "json", "yaml", "yml", "csv", "tsv", "xml", "ddl", "schema",
];
const MAX_FILE_SIZE: u64 = 512 * 1024;

fn context_root(data_dir: &Path, settings: &serde_json::Value) -> PathBuf {
    settings
        .get("contextDir")
        .and_then(serde_json::Value::as_str)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("contexts"))
}

fn allowed_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ALLOWED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// List regular files and directories with eligible descendants. Hidden and
/// symlink entries are omitted, as are files outside the allowlisted types.
pub(crate) fn list(data_dir: &Path, settings: &serde_json::Value) -> Vec<ContextEntry> {
    let root = context_root(data_dir, settings);
    if !root.exists() && std::fs::create_dir_all(&root).is_err() {
        return Vec::new();
    }
    let Ok(canonical_root) = root.canonicalize() else {
        return Vec::new();
    };
    if !canonical_root.is_dir() {
        return Vec::new();
    }
    scan(&canonical_root, &canonical_root)
}

fn scan(directory: &Path, root: &Path) -> Vec<ContextEntry> {
    let Ok(read_dir) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = read_dir.filter_map(Result::ok).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut result = Vec::new();
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        if file_type.is_dir() {
            let children = scan(&path, root);
            if !children.is_empty() {
                result.push(ContextEntry {
                    name,
                    path: relative,
                    is_dir: true,
                    size: None,
                    children: Some(children),
                });
            }
        } else if file_type.is_file() && allowed_file(&path) {
            let size = entry.metadata().ok().map(|metadata| metadata.len());
            result.push(ContextEntry {
                name,
                path: relative,
                is_dir: false,
                size,
                children: None,
            });
        }
    }
    result
}

/// Read selected paths after enforcing relative-path, root-containment,
/// regular-file, extension, UTF-8 and 512 KiB limits.
pub(crate) fn read_selected(
    data_dir: &Path,
    settings: &serde_json::Value,
    selected: &[String],
) -> Result<Vec<(String, String)>, String> {
    let configured_root = context_root(data_dir, settings);
    let root = configured_root
        .canonicalize()
        .map_err(|_| "The selected context is unavailable".to_owned())?;
    if !root.is_dir() {
        return Err("The selected context is unavailable".to_owned());
    }
    let mut result = Vec::new();
    for selected_path in selected {
        let relative = Path::new(selected_path);
        if relative.as_os_str().is_empty()
            || relative.is_absolute()
            || relative.components().next().is_none()
            || relative.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err("The selected context is unavailable".to_owned());
        }
        let canonical = root
            .join(relative)
            .canonicalize()
            .map_err(|_| "The selected context is unavailable".to_owned())?;
        if !canonical.starts_with(&root) {
            return Err("The selected context is unavailable".to_owned());
        }
        if canonical.is_dir() {
            collect_selected_directory(&canonical, &root, &mut result)?;
        } else {
            read_one(&canonical, &root, &mut result)?;
        }
    }
    Ok(result)
}

fn collect_selected_directory(
    directory: &Path,
    root: &Path,
    result: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(directory)
        .map_err(|_| "The selected context is unavailable".to_owned())?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|_| "The selected context is unavailable".to_owned())?;
        if file_type.is_dir() {
            collect_selected_directory(&entry.path(), root, result)?;
        } else if file_type.is_file() && allowed_file(&entry.path()) {
            read_one(&entry.path(), root, result)?;
        }
    }
    Ok(())
}

fn read_one(path: &Path, root: &Path, result: &mut Vec<(String, String)>) -> Result<(), String> {
    let canonical = path
        .canonicalize()
        .map_err(|_| "The selected context is unavailable".to_owned())?;
    let metadata = std::fs::metadata(&canonical)
        .map_err(|_| "The selected context is unavailable".to_owned())?;
    if !canonical.starts_with(root)
        || !metadata.is_file()
        || !allowed_file(&canonical)
        || metadata.len() > MAX_FILE_SIZE
    {
        return Err("The selected context is unavailable".to_owned());
    }
    let content = std::fs::read_to_string(&canonical)
        .map_err(|_| "The selected context is unavailable".to_owned())?;
    let display = canonical
        .strip_prefix(root)
        .map_err(|_| "The selected context is unavailable".to_owned())?
        .to_string_lossy()
        .into_owned();
    result.push((display, content));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    fn settings(context_dir: Option<&Path>) -> serde_json::Value {
        context_dir.map_or_else(
            || serde_json::json!({}),
            |path| serde_json::json!({ "contextDir": path }),
        )
    }

    #[test]
    fn lists_only_visible_allowlisted_files_and_reads_selected_content() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("contexts");
        std::fs::create_dir_all(root.join("schemas")).unwrap();
        std::fs::write(root.join("schemas/users.sql"), "select 1").unwrap();
        std::fs::write(root.join("notes.md"), "schema notes").unwrap();
        std::fs::write(root.join("secret.env"), "ignored").unwrap();
        std::fs::write(root.join(".hidden.sql"), "ignored").unwrap();
        std::fs::create_dir(root.join(".private")).unwrap();
        std::fs::write(root.join(".private/ignored.sql"), "ignored").unwrap();

        let entries = list(data.path(), &settings(None));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "notes.md");
        assert_eq!(entries[1].name, "schemas");
        let read = read_selected(data.path(), &settings(None), &["schemas".into()]).unwrap();
        assert_eq!(read, vec![("schemas/users.sql".into(), "select 1".into())]);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_paths_outside_context_root_and_oversized_files() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("contexts");
        let outside = data.path().join("outside.sql");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&outside, "outside").unwrap();
        symlink(&outside, root.join("escape.sql")).unwrap();
        std::fs::write(
            root.join("large.sql"),
            vec![b'x'; MAX_FILE_SIZE as usize + 1],
        )
        .unwrap();
        let config = settings(None);

        assert!(read_selected(data.path(), &config, &["../outside.sql".into()]).is_err());
        assert!(read_selected(data.path(), &config, &["escape.sql".into()]).is_err());
        assert!(read_selected(data.path(), &config, &["large.sql".into()]).is_err());
    }

    #[test]
    fn honors_the_explicit_context_directory_setting() {
        let data = tempfile::tempdir().unwrap();
        let custom = data.path().join("custom-context");
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(custom.join("schema.yaml"), "tables: []").unwrap();
        assert_eq!(list(data.path(), &settings(Some(&custom))).len(), 1);
    }
}
