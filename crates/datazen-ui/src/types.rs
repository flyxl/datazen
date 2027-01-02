
use crate::i18n::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableView {
    #[default]
    Data,
    Ddl,
    Columns,
    Indexes,
    ForeignKeys,
}

impl TableView {
    pub(crate) fn supported_by_bound_table(self, is_view: bool) -> bool {
        matches!(self, Self::Data | Self::Columns) || (is_view && self == Self::Ddl)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Connections,
    Workspace,
    WorkspacePages,
    Settings,
    Tools,
    Dashboards,
    Workflows,
    Wapps,
}

impl Section {
    pub const ALL: [Self; 8] = [
        Self::Connections,
        Self::Workspace,
        Self::WorkspacePages,
        Self::Settings,
        Self::Tools,
        Self::Dashboards,
        Self::Workflows,
        Self::Wapps,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Connections => "connections",
            Self::Workspace => "database-workspace",
            Self::WorkspacePages => "workspace",
            Self::Settings => "settings",
            Self::Tools => "tools",
            Self::Dashboards => "dashboards",
            Self::Workflows => "workflows",
            Self::Wapps => "wapps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Connections | Self::Workspace => t("nav.databases"),
            Self::WorkspacePages => t("nav.workspacePages"),
            Self::Settings => t("nav.settings"),
            Self::Tools => "Tools",
            Self::Dashboards => t("nav.dashboard"),
            Self::Workflows => t("nav.workflow"),
            Self::Wapps => t("nav.extensions"),
        }
    }
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum QuerySidebarPanel {
        #[default]
        Favorites => "Favorites",
        History => "History",
        Snippets => "Snippets",
    }
    pub fn label;
}

impl QuerySidebarPanel {
    pub const ALL: [QuerySidebarPanel; 3] = [
        QuerySidebarPanel::Favorites,
        QuerySidebarPanel::History,
        QuerySidebarPanel::Snippets,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultView {
    #[default]
    Table,
    Chart,
}
