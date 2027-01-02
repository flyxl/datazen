
use crate::ui::prelude::*;
use rune::{el, LiveRegion};

use crate::icons::ICON_DOWNLOAD;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ResultCompleteness {
        Pending => "pending",
        #[default]
        Complete => "complete",
        Truncated => "truncated",
    }
    pub fn as_str;
    pub fn from_str;
}

#[derive(Clone, Debug, Default)]
pub struct QueryResultArtifacts {
    pub execution_id: String,
    pub artifact_ids: Vec<String>,
    pub result_completeness: ResultCompleteness,
}

pub fn dedup_artifact_ids(artifacts: &QueryResultArtifacts) -> Vec<String> {
    let mut ids: Vec<String> = Vec::with_capacity(artifacts.artifact_ids.len());
    for id in &artifacts.artifact_ids {
        if !ids.iter().any(|seen| seen == id) {
            ids.push(id.clone());
        }
    }
    ids
}

pub fn should_render(artifacts: &QueryResultArtifacts) -> bool {
    artifacts.result_completeness != ResultCompleteness::Pending
        && !dedup_artifact_ids(artifacts).is_empty()
}

pub fn button_label(artifact_count: usize, index: usize) -> String {
    if artifact_count == 1 {
        t("query.artifactExport.action").to_owned()
    } else {
        t("query.artifactExport.numberedAction").replacen("{index}", &(index + 1).to_string(), 1)
    }
}

pub use crate::commands::artifact::ArtifactExportResponse as ArtifactExportReceipt;

pub fn export_error_message(failure_message: Option<&str>) -> String {
    match failure_message {
        Some(message) => message.to_owned(),
        None => t("query.artifactExport.failed").to_owned(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct ArtifactExportState {
    pub busy: bool,
    pub saved: bool,
    pub error: Option<String>,
}

impl ArtifactExportState {
    pub fn begin_export(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.saved = false;
        self.error = None;
        true
    }

    pub fn finish_export(&mut self, receipt: &ArtifactExportReceipt) {
        self.busy = false;
        if matches!(receipt, ArtifactExportReceipt::Saved { .. }) {
            self.saved = true;
        }
    }

    pub fn fail_export(&mut self, message: impl Into<String>) {
        self.busy = false;
        self.error = Some(message.into());
    }
}

pub type ReadExportStateFn<S> = fn(&S) -> &ArtifactExportState;

pub type BeginExportFn<S> = fn(&mut S) -> bool;

pub type ExportArtifactFn<S> = fn(&mut S, String, &mut rune::Tx);

pub struct QueryArtifactExport<S: 'static> {
    key: String,
    artifacts: QueryResultArtifacts,
    read_state: ReadExportStateFn<S>,
    begin_export: BeginExportFn<S>,
    on_export: Option<ExportArtifactFn<S>>,
}

impl<S: 'static> QueryArtifactExport<S> {
    pub fn new(
        artifacts: QueryResultArtifacts,
        read_state: ReadExportStateFn<S>,
        begin_export: BeginExportFn<S>,
    ) -> Self {
        Self {
            key: "query-artifact-export".to_string(),
            artifacts,
            read_state,
            begin_export,
            on_export: None,
        }
    }

    crate::ui::setters! {
        pub key: impl Into<String> => Into::into;
        pub on_export: ExportArtifactFn<S> => Some;
    }

    pub fn build(self, s: &S, dark: bool) -> El {
        if !should_render(&self.artifacts) {
            return el();
        }
        let k = kit(dark);
        let state = (self.read_state)(s);
        let ids = dedup_artifact_ids(&self.artifacts);
        let count = ids.len();

        let mut bar = crate::ui::layout::full_row(self.key.clone())
            .flex_wrap()
            .items_center()
            .gap(8.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .px(12.0)
            .py(6.0);

        for (index, artifact_id) in ids.iter().enumerate() {
            bar = bar.child(self.button(k, state, artifact_id, count, index));
        }

        bar.push_if(
            self.artifacts.result_completeness == ResultCompleteness::Truncated,
            || {
                typography::warning_caption(k, t("query.artifactExport.partial"))
                    .key(format!("{}-partial", self.key))
            },
        );
        bar.push_if(state.busy, || {
            typography::compact(k, t("query.artifactExport.saving"))
                .key(format!("{}-saving", self.key))
                .role("status")
                .live_region(LiveRegion::Polite)
        });
        bar.push_if(state.saved, || {
            typography::compact(k, t("query.artifactExport.saved"))
                .key(format!("{}-saved", self.key))
                .role("status")
                .live_region(LiveRegion::Polite)
        });
        bar.push_some(state.error.as_ref(), |error| {
            typography::error_caption(k, error.clone())
                .key(format!("{}-error", self.key))
                .role("alert")
                .live_region(LiveRegion::Assertive)
        });
        bar
    }

    fn button(
        &self,
        k: &Kit,
        state: &ArtifactExportState,
        artifact_id: &str,
        count: usize,
        index: usize,
    ) -> El {
        let base = format!("{}-button-{index}", self.key);
        let mut button = row()
            .key(base.clone())
            .role("button")
            .focusable(!state.busy)
            .disabled(state.busy)
            .items_center()
            .gap(4.0)
            .px(6.0)
            .py(2.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.c.hover)
            .child(
                icon(&ICON_DOWNLOAD, 12.0)
                    .key(format!("{base}-icon"))
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .child(typography::caption(k, button_label(count, index)).key(format!("{base}-label")));
        if state.busy {
            button = button.opacity(0.5);
        } else if let Some(on_export) = self.on_export {
            let id = artifact_id.to_owned();
            let begin = self.begin_export;
            button = button.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                if begin(s) {
                    on_export(s, id.clone(), tx);
                }
            });
        }
        button
    }
}
