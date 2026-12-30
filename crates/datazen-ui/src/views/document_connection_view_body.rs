//! Rendering halves of the document connection view. Every branch is driven by
//! the host-owned VM from `document_connection_view.rs`; no state or IPC lives
//! in this module. Keys mirror the React structure (see the main module docs).

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use std::rc::Rc;

use rune::{col, row, text, El, TextEdit};
use rune_kit::ButtonVariant;

use crate::i18n::t;
use crate::icons::{ICON_PLUS, ICON_REFRESH, ICON_TRASH};
use crate::ui::bind_action as emit;
use crate::ui::copyable::CopyableError;
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::spinner::{Spinner, SpinnerSize};
use crate::ui::table::{CellValue, Column, DataTable, Row};

use super::{DocAction, DocTab, DocumentViewVm};

type ActionFn<S> = Rc<dyn Fn(&mut S, DocAction) + 'static>;

/// Compose the whole view (header + active tab body) into `layer`.
pub fn build_body<S: 'static>(
    vm: &DocumentViewVm,
    on_action: Option<ActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_body_with_filter(vm, on_action, None, None, None, dark, layer);
}

pub(crate) fn build_body_with_filter<S: 'static>(
    vm: &DocumentViewVm,
    on_action: Option<ActionFn<S>>,
    filter: Option<El>,
    editor: Option<El>,
    query_editor: Option<El>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    let mut root = layout::full_column("doc-view")
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .gap(0.0);

    // Header: refresh, two tabs and the connection name.
    let refresh = button::small("", ButtonVariant::Ghost)
        .icon(&ICON_REFRESH)
        .build_keyed(k, "doc-view-refresh")
        .on_press(emit(&on_action, DocAction::Refresh));
    let tab_documents = tab_button(
        "doc-view-tab-documents",
        t("docView.documents"),
        vm.active_tab == DocTab::Documents,
        dark,
        &on_action,
        DocAction::SelectTab(DocTab::Documents),
    );
    let tab_queries = tab_button(
        "doc-view-tab-queries",
        t("docView.queries"),
        vm.active_tab == DocTab::Queries,
        dark,
        &on_action,
        DocAction::SelectTab(DocTab::Queries),
    );

    root = root.child(
        layout::flexible_row("doc-view-header")
            .h(36.0)
            .gap(8.0)
            .center_y()
            .child(refresh)
            .child(tab_documents)
            .children((!vm.hide_queries).then_some(tab_queries))
            .child(row().flex_width())
            .child(
                text(vm.connection_name.clone())
                    .key("doc-view-connection-name")
                    .color(k.c.text_muted)
                    .wrap(),
            ),
    );

    if vm.active_tab == DocTab::Documents {
        root = root.child(build_documents(vm, &on_action, filter, editor, dark));
    } else {
        root = root.child(build_queries(vm, &on_action, query_editor, dark));
    }
    layer.push(root);
}

fn tab_button_plain(key: &str, label: &str, selected: bool, dark: bool) -> El {
    let theme = kit(dark);
    col()
        .key(key)
        .role("button")
        .focusable(true)
        .label(label)
        .h(32.0)
        .px(12.0)
        .child(
            row().grow(1.0).center().child(
                text(label)
                    .color(if selected {
                        theme.c.text_base
                    } else {
                        theme.c.text_muted
                    })
                    .wrap(),
            ),
        )
        .children(selected.then(|| {
            row()
                .key(format!("{key}-underline"))
                .h(2.0)
                .w_full()
                .fill(theme.c.text_base)
        }))
}

fn tab_button<S: 'static>(
    key: &str,
    label: &str,
    selected: bool,
    dark: bool,
    on_action: &Option<ActionFn<S>>,
    action: DocAction,
) -> El {
    tab_button_plain(key, label, selected, dark).on_press(emit(on_action, action))
}

fn build_documents<S: 'static>(
    vm: &DocumentViewVm,
    on_action: &Option<ActionFn<S>>,
    filter: Option<El>,
    editor: Option<El>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut root = layout::full_row("doc-view-documents")
        .flex_height()
        .min_w(0.0);

    // Sidebar: databases, collection search and collections.
    let mut sidebar = col()
        .key("doc-view-sidebar")
        .w(224.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    sidebar = sidebar.child(
        text(t("docView.databases"))
            .key("doc-view-databases")
            .color(k.c.text_muted)
            .wrap(),
    );
    if vm.loading_databases {
        sidebar = sidebar.child(loading_row("doc-view-db-loading", dark));
    }
    for db in &vm.databases {
        let action = DocAction::SelectDb(db.clone());
        sidebar = sidebar.child(
            crate::ui::button::action(format!("doc-view-db-{db}"), db.clone())
                .w_full()
                .px(8.0)
                .py(4.0)
                .child(
                    text(db.clone())
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap(),
                )
                .on_press(emit(on_action, action)),
        );
    }
    sidebar = sidebar.child(
        TextField::new(
            "doc-view-collection-search",
            &TextEdit::new(vm.collection_filter.clone()),
        )
        .placeholder(t("docView.searchCollections"))
        .disabled(true)
        .build(dark),
    );
    sidebar = sidebar.child(
        text(t("docView.collections"))
            .key("doc-view-collections")
            .color(k.c.text_muted)
            .wrap(),
    );
    if vm.collections_loading {
        sidebar = sidebar.child(loading_row("doc-view-collections-loading", dark));
    }
    if !vm.collections_loading && vm.filtered_collections().is_empty() {
        sidebar = sidebar.child(
            text(t("docView.noCollections"))
                .key("doc-view-no-collections")
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    for collection in vm.filtered_collections() {
        let action = DocAction::SelectCollection(collection.clone());
        sidebar = sidebar.child(
            crate::ui::button::action(
                format!("doc-view-collection-{collection}"),
                collection.clone(),
            )
            .w_full()
            .px(8.0)
            .py(4.0)
            .child(
                text(collection.clone())
                    .color(k.c.text_base)
                    .selectable(true)
                    .wrap(),
            )
            .on_press(emit(on_action, action)),
        );
    }
    root = root.child(sidebar);

    // Main column.
    let mut main = layout::pane("doc-view-main").min_w(0.0);
    if let (Some(db), Some(collection)) = (vm.selected_db.as_ref(), vm.selected_collection.as_ref())
    {
        main = main.child(build_toolbar(vm, db, collection, on_action, filter, dark));
        if !vm.filter_error.is_empty() {
            main = main.child(
                CopyableError::new("doc-view-filter-error", vm.filter_error.clone()).build::<S>(k),
            );
        }
        if !vm.docs_error.is_empty() {
            main = main.child(
                CopyableError::new("doc-view-docs-error", vm.docs_error.clone()).build::<S>(k),
            );
        }
        let mut content = layout::full_row("doc-view-content")
            .flex_height()
            .min_w(0.0);
        content = content.child(build_results(vm, on_action, dark));
        if vm.show_editor() {
            content = content.child(build_detail_editor(vm, on_action, editor, dark));
        }
        main = main.child(content);
    } else {
        main = main.child(
            layout::full_row("doc-view-select-collection")
                .flex_height()
                .center()
                .child(
                    text(t("docView.selectCollection"))
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    }
    root.child(main)
}

fn build_toolbar<S: 'static>(
    vm: &DocumentViewVm,
    db: &str,
    collection: &str,
    on_action: &Option<ActionFn<S>>,
    filter: Option<El>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let filter = filter.unwrap_or_else(|| {
        TextField::new("doc-view-filter", &TextEdit::new(vm.filter_text.clone()))
            .width(220.0)
            .shrink()
            .placeholder("{\"status\":\"paid\"}")
            .disabled(true)
            .build(dark)
    });
    let apply = button::small(t("docView.applyFilter"), ButtonVariant::Contrast)
        .disabled(vm.docs_loading)
        .build_keyed(k, "doc-view-apply-filter")
        .on_press(emit(on_action, DocAction::ApplyFilter));
    let insert = button::small(t("docView.insert"), ButtonVariant::Ghost)
        .icon(&ICON_PLUS)
        .disabled(vm.docs_loading || vm.mutating)
        .build_keyed(k, "doc-view-insert")
        .on_press(emit(on_action, DocAction::InsertNew));
    let mut toolbar = layout::flexible_aligned_row("doc-view-toolbar", 8.0)
        .child(
            text(format!("{db}.{collection}"))
                .key("doc-view-selection")
                .color(k.c.text_base)
                .wrap(),
        )
        .child(filter)
        .child(apply)
        .children((!vm.host_read_only).then_some(insert));
    if vm.result.is_some() {
        toolbar = toolbar.child(
            text(t("docView.docCount").replace("{count}", &vm.doc_count().to_string()))
                .key("doc-view-doc-count")
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    toolbar
}

fn build_results<S: 'static>(
    vm: &DocumentViewVm,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let mut column = layout::pane("doc-view-results").min_w(0.0);
    if vm.docs_loading {
        return column.child(loading_row("doc-view-docs-loading", dark));
    }
    let Some(result) = vm.result.as_ref() else {
        return column.child(
            layout::full_row("doc-view-no-documents")
                .flex_height()
                .center()
                .child(
                    text(t("docView.noDocuments"))
                        .color(kit(dark).c.text_muted)
                        .wrap(),
                ),
        );
    };
    let columns: Vec<Column> = result
        .columns
        .iter()
        .map(|name| Column::new(name.clone()))
        .collect();
    let rows: Vec<Row> = result
        .rows
        .iter()
        .map(|row| {
            Row::from(
                row.iter()
                    .map(|cell| CellValue::new(cell.clone()).mono())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut table = DataTable::new("doc-view-result", &columns)
        .rows(rows)
        .selected(vm.selected_row_idx);
    if let Some(on_action) = on_action.clone() {
        table = table.on_select(move |s: &mut S, index| on_action(s, DocAction::SelectRow(index)));
    }
    column = column.child(table.build(dark));
    column
}

fn build_detail_editor<S: 'static>(
    vm: &DocumentViewVm,
    on_action: &Option<ActionFn<S>>,
    editor: Option<El>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let title = if vm.insert_mode {
        t("docView.insert")
    } else {
        t("docView.documentDetail")
    };
    let has_id = vm.has_document_id();
    let mut header = layout::flexible_aligned_row("doc-view-detail-header", 4.0).child(
        text(title)
            .key("doc-view-detail-title")
            .color(k.c.text_base)
            .wrap(),
    );

    let insert = button::small(
        t("docView.insert"),
        if vm.insert_mode {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        },
    )
    .icon(&ICON_PLUS)
    .disabled(vm.mutating)
    .build_keyed(k, "doc-view-detail-insert")
    .on_press(emit(
        on_action,
        if vm.insert_mode {
            DocAction::InsertDocument
        } else {
            DocAction::InsertNew
        },
    ));
    header = header.children((!vm.host_read_only).then_some(insert));
    if !vm.host_read_only && !vm.insert_mode {
        header = header.child(
            button::small(t("common.save"), ButtonVariant::Contrast)
                .disabled(vm.mutating || !has_id)
                .build_keyed(k, "doc-view-detail-save")
                .on_press(emit(on_action, DocAction::SaveDocument)),
        );
        header = header.child(
            button::small(t("common.delete"), ButtonVariant::Ghost)
                .icon(&ICON_TRASH)
                .disabled(vm.mutating || !has_id)
                .build_keyed(k, "doc-view-detail-delete")
                .on_press(emit(on_action, DocAction::DeleteDocument)),
        );
    }
    header = header.child(
        row()
            .key("doc-view-detail-close")
            .role("button")
            .focusable(true)
            .w(20.0)
            .h(20.0)
            .center()
            .child(text("×").color(k.c.text_muted).wrap())
            .on_press(emit(on_action, DocAction::CloseEditor)),
    );

    let mut detail = col()
        .key("doc-view-detail")
        .w(420.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .gap(8.0)
        .child(header);
    if !has_id && !vm.insert_mode {
        detail = detail.child(
            text(t("docView.noIdHint"))
                .key("doc-view-detail-no-id")
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    if !vm.edit_error.is_empty() {
        detail = detail.child(
            CopyableError::new("doc-view-detail-error", vm.edit_error.clone()).build::<S>(k),
        );
    }
    detail.child(editor.unwrap_or_else(|| {
        layout::pane("doc-view-detail-edit")
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .framed(k, k.radius.md, k.c.layer_01)
            .padding(8.0)
            .child(
                typography::code(k, vm.edit_text.clone())
                    .key("doc-view-detail-json")
                    .selectable(true)
                    .wrap_anywhere(),
            )
    }))
}

fn build_queries<S: 'static>(
    vm: &DocumentViewVm,
    on_action: &Option<ActionFn<S>>,
    editor: Option<El>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let live_editor = editor.is_some();
    let query = &vm.query;
    let execute = button::small(t("query.execute"), ButtonVariant::Contrast)
        .disabled(query.running || (live_editor && vm.selected_collection.is_none()))
        .build_keyed(k, "doc-view-query-execute")
        .on_press(emit(on_action, DocAction::QueryExecute));
    let mut root = layout::pane("doc-view-queries").min_w(0.0);
    root =
        root.child(
            layout::flexible_row("doc-view-query-header")
                .h(36.0)
                .gap(8.0)
                .center_y()
                .child(execute)
                .children(live_editor.then(|| {
                    typography::secondary(k, format!("⌘+Enter — {}", t("docView.queries")))
                }))
                .child(row().flex_width())
                .child(
                    query
                        .elapsed_ms
                        .map(|ms| text(format!("{ms} ms")).color(k.c.text_muted).wrap())
                        .unwrap_or_else(|| text(String::new())),
                ),
        );
    root = root.child(editor.unwrap_or_else(|| {
        TextField::new("doc-view-query-editor", &TextEdit::new(query.sql.clone()))
            .height(120.0)
            .disabled(true)
            .build(dark)
    }));
    if query.running && query.results.is_empty() {
        root = root.child(loading_row("doc-view-query-running", dark));
    }
    if !query.error.is_empty() && !query.running {
        root = root
            .child(CopyableError::new("doc-view-query-error", query.error.clone()).build::<S>(k));
    }
    if !query.results.is_empty() {
        let result = &query.results[query.active_result_idx.min(query.results.len() - 1)];
        let columns: Vec<Column> = result
            .columns
            .iter()
            .map(|name| Column::new(name.clone()))
            .collect();
        let rows: Vec<Row> = result
            .rows
            .iter()
            .map(|row| {
                Row::from(
                    row.iter()
                        .map(|cell| CellValue::new(cell.clone()).mono())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        root = root.child(
            DataTable::new("doc-view-query-result", &columns)
                .rows(rows)
                .build(dark),
        );
    }
    if query.results.is_empty() && !query.running && query.error.is_empty() {
        root = root.child(
            layout::full_row("doc-view-query-hint")
                .flex_height()
                .center()
                .child(text(t("docView.queryHint")).color(k.c.text_muted).wrap()),
        );
    }
    root
}

fn loading_row(key: &str, dark: bool) -> El {
    layout::full_row(key)
        .flex_height()
        .center()
        .gap(8.0)
        .child(
            Spinner::new(format!("{key}-spinner"))
                .size(SpinnerSize::Lg)
                .build(dark),
        )
        .child(
            text(t("common.loading"))
                .color(kit(dark).c.text_muted)
                .wrap(),
        )
}
