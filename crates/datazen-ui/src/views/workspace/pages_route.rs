use std::{collections::BTreeMap, rc::Rc};

use datazen_ui_api::WappListError;
use rune::{col, text, El};

use crate::{
    constants::{
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT, WORKSPACE_SIDEBAR_WIDTH_KEY, WORKSPACE_SIDEBAR_WIDTH_MAX,
        WORKSPACE_SIDEBAR_WIDTH_MIN,
    },
    i18n::t,
    splitter::{splitter_handle, splitter_size, SplitAxis},
    AppState, Section,
};

use super::{workspace_pages::derive_workspace_pages, workspace_view::WorkspaceView};

pub(super) fn view(state: &AppState, dark: bool) -> El {
    let pages = derive_workspace_pages(&state.wapps);
    let width = splitter_size(
        state,
        WORKSPACE_SIDEBAR_WIDTH_KEY,
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT,
    );
    let resize = splitter_handle(
        state,
        WORKSPACE_SIDEBAR_WIDTH_KEY,
        SplitAxis::Vertical,
        WORKSPACE_SIDEBAR_WIDTH_MIN,
        WORKSPACE_SIDEBAR_WIDTH_MAX,
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT,
    );
    let workspace = WorkspaceView::<AppState>::new(&pages, &[], &BTreeMap::new(), None)
        .sidebar_width(width as f32)
        .resize_handle(resize)
        .on_open_extensions(Rc::new(|state| state.select(Section::Wapps)))
        .build(dark);

    let status = match state.wapps_list_problem {
        Some(WappListError::Unavailable) => Some(t("extensions.page.nativeListUnavailable")),
        Some(WappListError::Unreadable) => Some(t("extensions.page.nativeListUnreadable")),
        None if !pages.is_empty() => Some(t("workspace.nativeReadOnly")),
        None if state.wapps_pending.is_some() => Some(t("extensions.page.nativeRefreshing")),
        None => None,
    };
    let Some(status) = status else {
        return workspace;
    };
    let theme = crate::ui::theme::app_theme(dark);
    col()
        .w_full()
        .h_full()
        .child(
            text(status)
                .key("workspace-pages-status")
                .font(rune::tok::type_::LABEL)
                .color(theme.text_secondary)
                .padding(8.0)
                .w_full()
                .wrap(),
        )
        .child(col().w_full().grow(1.0).min_h(0.0).child(workspace))
}
