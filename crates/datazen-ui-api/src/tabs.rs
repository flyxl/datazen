//! Workspace tabs for tables, queries, and database objects. Titles may repeat.
//! Empty titles are rejected. Ids start at 1 and are never reused.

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

    /// A catalog identifier can include leading or trailing spaces. Keep it
    /// intact when the workspace reuses the title for a scoped read.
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

    /// Returns false when `id` is not open. The previous selection stays.
    pub fn select(&mut self, id: u32) -> bool {
        if !self.tabs.iter().any(|tab| tab.id == id) {
            return false;
        }
        self.selected = Some(id);
        true
    }

    /// Clear the active tab while keeping every open tab available for later
    /// selection. Returns whether an active tab was cleared.
    pub fn clear_selection(&mut self) -> bool {
        self.selected.take().is_some()
    }

    /// Closing the selected tab selects the tab on its left, or the new first tab
    /// when the closed tab was first. Closing the last tab clears the selection.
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
mod tests {
    use super::*;

    #[test]
    fn same_titles_cannot_change_the_selected_kind_or_retarget_closed_tabs() {
        let mut tabs = Tabs::new();
        let table = tabs.open(TabKind::Table, "orders").unwrap();
        let query = tabs.open(TabKind::Query, "orders").unwrap();
        assert_eq!(tabs.selected_query(), tabs.get(query));
        assert!(tabs.selected_table().is_none());
        let object = tabs.open(TabKind::Object, "orders").unwrap();
        assert!(tabs.selected_query().is_none() && tabs.selected_table().is_none());
        assert!(tabs.close(object) && tabs.close(query));
        assert!(tabs.get(query).is_none());
        assert_eq!(tabs.selected_table().map(|t| t.id), Some(table));
        assert!(tabs.clear_selection());
        assert!(tabs.selected_table().is_none() && tabs.selected_query().is_none());
        assert!(tabs.get(table).is_some());
    }

    #[test]
    fn opening_two_tables_selects_the_second_and_closing_it_returns_to_the_first() {
        let mut tabs = Tabs::new();
        let first = tabs.open(TabKind::Table, "customers").unwrap();
        let second = tabs.open(TabKind::Table, "orders").unwrap();
        assert_eq!(tabs.tabs().len(), 2);
        assert_eq!(tabs.selected().map(|tab| tab.id), Some(second));
        assert!(tabs.close(second));
        assert_eq!(tabs.tabs().len(), 1);
        assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
        assert_eq!(tabs.selected().map(|tab| tab.kind), Some(TabKind::Table));
    }

    #[test]
    fn blank_titles_and_unknown_ids_do_not_change_the_open_set() {
        let mut tabs = Tabs::new();
        assert!(tabs.open(TabKind::Query, "  ").is_none());
        let id = tabs.open(TabKind::Query, " draft ").unwrap();
        assert_eq!(tabs.selected().unwrap().title, "draft");
        assert!(!tabs.select(id + 9));
        assert_eq!(tabs.selected().unwrap().id, id);
        assert!(!tabs.close(id + 9));
        assert_eq!(tabs.tabs().len(), 1);
    }

    #[test]
    fn bound_identifiers_keep_spaces_while_ordinary_titles_are_trimmed() {
        let mut tabs = Tabs::new();
        let mut target = crate::NativeStructureTarget {
            connection: "test".into(),
            session: 7,
            database: "db".into(),
            schema: "main".into(),
            table: " orders ".into(),
        };
        let bound = tabs.open_bound_table(&target).unwrap();
        assert_eq!(tabs.selected().unwrap().title, " orders ");
        let regular = tabs.open(TabKind::Table, &target.table).unwrap();
        assert_eq!(tabs.selected().unwrap().title, "orders");
        assert_ne!(regular, bound);
        target.table.clear();
        assert!(tabs.open_bound_table(&target).is_none());
        assert_eq!(tabs.selected().unwrap().id, regular);
        assert!(tabs.select(bound));
        assert_eq!(tabs.selected().unwrap().title, " orders ");
    }

    #[test]
    fn clearing_selection_keeps_open_tabs_and_can_select_them_again() {
        let mut tabs = Tabs::new();
        let first = tabs.open(TabKind::Query, "draft").unwrap();
        let second = tabs.open(TabKind::Table, "customers").unwrap();

        assert!(tabs.clear_selection());
        assert_eq!(tabs.tabs().len(), 2);
        assert!(tabs.selected().is_none());
        assert!(!tabs.clear_selection());
        assert!(tabs.select(first));
        assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
        assert!(tabs.close(second));
        assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
    }
}
