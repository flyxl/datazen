
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Table,
    Query,
    Object,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: u32,
    pub kind: TabKind,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    next_id: u32,
    tabs: Vec<Tab>,
    selected: Option<u32>,
}

impl Default for Tabs {
    fn default() -> Self {
        Self::new()
    }
}

impl Tabs {
    pub fn new() -> Self {
        Self {
            next_id: 0,
            tabs: Vec::new(),
            selected: None,
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn get(&self, id: u32) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn selected(&self) -> Option<&Tab> {
        self.selected.and_then(|id| self.get(id))
    }

    pub fn selected_table(&self) -> Option<&Tab> {
        self.selected().filter(|tab| tab.kind == TabKind::Table)
    }

    pub fn selected_query(&self) -> Option<&Tab> {
        self.selected().filter(|tab| tab.kind == TabKind::Query)
    }

    pub fn open(&mut self, kind: TabKind, title: &str) -> Option<u32> {
        self.open_title(kind, title.trim())
    }

    pub fn open_bound_table(&mut self, target: &crate::NativeStructureTarget) -> Option<u32> {
        self.open_title(TabKind::Table, &target.table)
    }

    fn open_title(&mut self, kind: TabKind, title: &str) -> Option<u32> {
        if title.is_empty() {
            return None;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.push(Tab {
            id,
            kind,
            title: title.to_owned(),
        });
        self.selected = Some(id);
        Some(id)
    }

    pub fn select(&mut self, id: u32) -> bool {
        if !self.tabs.iter().any(|tab| tab.id == id) {
            return false;
        }
        self.selected = Some(id);
        true
    }

    pub fn clear_selection(&mut self) -> bool {
        self.selected.take().is_some()
    }

    pub fn close(&mut self, id: u32) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        let was_selected = self.selected == Some(id);
        self.tabs.remove(index);
        if was_selected {
            self.selected = if self.tabs.is_empty() {
                None
            } else if index == 0 {
                Some(self.tabs[0].id)
            } else {
                Some(self.tabs[index - 1].id)
            };
        }
        true
    }
}

#[cfg(test)]
mod tests;
