
pub fn workspace_tab_key(wapp_id: &str, page_id: &str) -> String {
    format!("{wapp_id}:{page_id}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTab {
    pub key: String,
    pub wapp_id: String,
    pub page_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub version: String,
}

impl WorkspaceTab {
    pub fn with_key(
        wapp_id: impl Into<String>,
        page_id: impl Into<String>,
        title: impl Into<String>,
        icon: Option<String>,
        version: impl Into<String>,
    ) -> Self {
        let wapp_id = wapp_id.into();
        let page_id = page_id.into();
        Self {
            key: workspace_tab_key(&wapp_id, &page_id),
            wapp_id,
            page_id,
            title: title.into(),
            icon,
            version: version.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceTabsStore {
    pub tabs: Vec<WorkspaceTab>,
    pub active_key: Option<String>,
}

impl WorkspaceTabsStore {
    pub fn open(&mut self, tab: WorkspaceTab) {
        match self
            .tabs
            .iter()
            .position(|existing| existing.key == tab.key)
        {
            Some(index) => {
                self.tabs[index] = tab.clone();
                self.active_key = Some(tab.key);
            }
            None => {
                self.tabs.push(tab.clone());
                self.active_key = Some(tab.key);
            }
        }
    }

    pub fn close(&mut self, key: &str) {
        let Some(index) = self.tabs.iter().position(|tab| tab.key == key) else {
            return;
        };
        if self.active_key.as_deref() != Some(key) {
            self.tabs.remove(index);
            return;
        }
        self.tabs.remove(index);
        self.active_key = self.neighbor_after_close(index);
    }

    pub fn activate(&mut self, key: &str) {
        if self.tabs.iter().any(|tab| tab.key == key) {
            self.active_key = Some(key.to_string());
        }
    }

    pub fn close_by_wapp(&mut self, wapp_id: &str) {
        let Some(first_removed_index) = self.tabs.iter().position(|tab| tab.wapp_id == wapp_id)
        else {
            return;
        };
        let active_survives = self
            .active_key
            .as_deref()
            .map(|active| {
                self.tabs
                    .iter()
                    .any(|tab| tab.key == active && tab.wapp_id != wapp_id)
            })
            .unwrap_or(false);
        self.tabs.retain(|tab| tab.wapp_id != wapp_id);
        if active_survives {
            return;
        }
        self.active_key = self.neighbor_after_close(first_removed_index);
    }

    fn neighbor_after_close(&self, index: usize) -> Option<String> {
        self.tabs
            .get(index)
            .or_else(|| {
                if index > 0 {
                    self.tabs.get(index - 1)
                } else {
                    None
                }
            })
            .map(|tab| tab.key.clone())
    }
}
