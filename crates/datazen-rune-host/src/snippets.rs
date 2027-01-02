
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(serde::Serialize, serde::Deserialize)]
struct SnippetRow {
    name: String,
    sql: String,
    #[serde(
        default,
        rename = "datazenSnippetSettingsV1",
        skip_serializing_if = "Option::is_none"
    )]
    metadata: Option<datazen_ui_api::SnippetMetadata>,
}

impl From<SnippetRow> for datazen_ui_api::Snippet {
    fn from(row: SnippetRow) -> Self {
        Self {
            name: row.name,
            sql: row.sql,
            metadata: row.metadata,
        }
    }
}

impl From<&datazen_ui_api::Snippet> for SnippetRow {
    fn from(snippet: &datazen_ui_api::Snippet) -> Self {
        Self {
            name: snippet.name.clone(),
            sql: snippet.sql.clone(),
            metadata: snippet.metadata.clone(),
        }
    }
}

pub struct FileSnippets {
    path: PathBuf,
    state: Mutex<Arc<Vec<datazen_ui_api::Snippet>>>,
}

impl FileSnippets {
    pub fn open(path: &Path) -> Result<Self, String> {
        let rows = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => Vec::new(),
            Ok(text) => serde_json::from_str::<Vec<SnippetRow>>(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))?,
        };
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(Arc::new(rows.into_iter().map(Into::into).collect())),
        })
    }

    #[cfg(not(unix))]
    fn persist(&self, snippets: &[datazen_ui_api::Snippet]) -> Result<(), String> {
        let rows: Vec<SnippetRow> = snippets.iter().map(Into::into).collect();
        let text = serde_json::to_string_pretty(&rows)
            .map_err(|error| format!("serialize the snippets: {error}"))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) fn snapshot(&self) -> Arc<Vec<datazen_ui_api::Snippet>> {
        Arc::clone(&self.state.lock().expect("the snippets lock"))
    }

    pub fn list(&self) -> Vec<datazen_ui_api::Snippet> {
        self.snapshot().as_ref().clone()
    }

    #[cfg(not(unix))]
    fn commit(
        &self,
        propose: impl FnOnce(&mut Vec<datazen_ui_api::Snippet>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut current = self.state.lock().expect("the snippets lock");
        let mut next = current.as_ref().clone();
        propose(&mut next)?;
        self.persist(&next)?;
        *current = Arc::new(next);
        Ok(())
    }

    #[cfg(not(unix))]
    pub fn save(&self, name: &str, sql: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("snippet name is required".into());
        }
        self.commit(|next| {
            if next.iter().any(|snippet| snippet.name == name) {
                return Err(format!("a snippet named {name} already exists"));
            }
            next.push(datazen_ui_api::Snippet {
                name: name.to_owned(),
                sql: sql.to_owned(),
                metadata: None,
            });
            Ok(())
        })
    }

    #[cfg(not(unix))]
    pub fn update(&self, name: &str, sql: &str) -> Result<(), String> {
        self.commit(|next| {
            let snippet = next
                .iter_mut()
                .find(|snippet| snippet.name == name)
                .ok_or_else(|| format!("no snippet named {name}"))?;
            snippet.sql = sql.to_owned();
            Ok(())
        })
    }

    #[cfg(not(unix))]
    pub fn delete(&self, name: &str) -> Result<(), String> {
        self.commit(|next| {
            let before = next.len();
            next.retain(|snippet| snippet.name != name);
            if next.len() == before {
                return Err(format!("no snippet named {name}"));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(unix)]
mod latest;
