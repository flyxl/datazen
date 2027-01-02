use datazen::workspace_apps::summary::{
    WappAiToolSummary as CoreAiTool, WappPageSummary as CorePage, WappSummary as CoreSummary,
    WappThemeSummary as CoreTheme,
};
use datazen_ui_api::types::wapp::{
    WappAiToolSummary, WappPageSummary, WappPermission, WappSummary, WappThemeSummary,
};

pub(super) fn from_core(summary: CoreSummary) -> Result<WappSummary, ()> {
    let CoreSummary {
        id,
        name,
        version,
        api_version,
        author,
        description,
        icon,
        enabled,
        permissions,
        pages,
        themes,
        ai_tools,
    } = summary;
    let permissions = permissions
        .into_iter()
        .map(|permission| match permission.as_str() {
            "context:connections" => Ok(WappPermission::ContextConnections),
            "command:invoke" => Ok(WappPermission::CommandInvoke),
            "session:stateful" => Ok(WappPermission::SessionStateful),
            "storage:local" => Ok(WappPermission::StorageLocal),
            "ui:notify" => Ok(WappPermission::UiNotify),
            _ => Err(()),
        })
        .collect::<Result<_, _>>()?;
    Ok(WappSummary {
        id,
        name,
        version,
        api_version,
        author,
        description,
        icon,
        enabled,
        permissions,
        pages: pages
            .into_iter()
            .map(|CorePage { id, title, icon }| WappPageSummary { id, title, icon })
            .collect(),
        themes: themes
            .into_iter()
            .map(|CoreTheme { id, name, modes }| WappThemeSummary { id, name, modes })
            .collect(),
        ai_tools: (!ai_tools.is_empty()).then(|| {
            ai_tools
                .into_iter()
                .map(
                    |CoreAiTool {
                         name,
                         description,
                         read_only,
                     }| WappAiToolSummary {
                        name,
                        description: (!description.is_empty()).then_some(description),
                        read_only,
                    },
                )
                .collect()
        }),
    })
}

#[cfg(test)]
mod tests;
