pub const DOCS_BASE_EN: &str = "https://flyxl.github.io/datazen-site/manual.html";
pub const DOCS_BASE_ZH: &str = "https://flyxl.github.io/datazen-site/zh/manual.html";

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DocsSectionId {
        Overview => "overview",
        Features => "features",
        Ai => "ai",
        Context => "context",
        Workflows => "workflows",
        OpsDashboard => "opsDashboard",
        DataSync => "dataSync",
        DataTransfer => "dataTransfer",
        SchemaDiff => "schemaDiff",
    }
}

impl DocsSectionId {
    pub fn anchor(self) -> &'static str {
        match self {
            Self::Overview => "ui",
            Self::Features => "charts",
            Self::Ai => "ai",
            Self::Context => "ai",
            Self::Workflows => "workflow",
            Self::OpsDashboard => "dashboard",
            Self::DataSync => "data-sync",
            Self::DataTransfer => "data-transfer",
            Self::SchemaDiff => "schema-diff",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "overview" => Some(Self::Overview),
            "features" => Some(Self::Features),
            "ai" => Some(Self::Ai),
            "context" => Some(Self::Context),
            "workflows" => Some(Self::Workflows),
            "opsDashboard" => Some(Self::OpsDashboard),
            "dataSync" => Some(Self::DataSync),
            "dataTransfer" => Some(Self::DataTransfer),
            "schemaDiff" => Some(Self::SchemaDiff),
            _ => None,
        }
    }
}

pub fn is_chinese_ui_language(language: &str) -> bool {
    language.starts_with("zh")
}

pub fn build_docs_url(language: &str, section: Option<&str>) -> String {
    let base = if is_chinese_ui_language(language) {
        DOCS_BASE_ZH
    } else {
        DOCS_BASE_EN
    };
    match section
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .and_then(DocsSectionId::parse)
    {
        Some(id) => format!("{base}#{}", id.anchor()),
        None => base.to_owned(),
    }
}

#[cfg(test)]
mod tests;
