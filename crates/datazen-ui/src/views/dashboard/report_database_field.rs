use crate::{i18n::t, state_def::AppState};
use rune::{col, text, El};
use rune_kit::{Kit, Select, SelectAppearance};

pub(super) fn build(
    key: &str,
    databases: &[String],
    current: Option<&str>,
    open: bool,
    k: &Kit,
    layer: &mut Vec<El>,
    toggle: impl Fn(&mut AppState) + 'static,
    close: impl Fn(&mut AppState) + 'static,
    choose: impl Fn(&mut AppState, &str) + Clone + 'static,
) -> El {
    let label = t("dashboard.reportDatabase");
    let control = Select::new(key, databases)
        .current(current)
        .open(open)
        .appearance(SelectAppearance::Field)
        .fill()
        .label(label)
        .placeholder(t("dashboard.selectReportDatabase"))
        .on_toggle(toggle)
        .on_close(close)
        .on_choose(move |state, database, _| choose(state, database))
        .build(k, layer);
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(k.ty.text_xsmall).color(k.c.text_muted))
        .child(control)
}
