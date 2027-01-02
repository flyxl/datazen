use crate::state_def::AppState;
use datazen_ui_api::native_csv_import::{CsvImportChoice, CsvImportReview};
use datazen_ui_api::AdapterJob;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    Review,
    Append,
}

#[derive(Default)]
pub(crate) struct NativeCsvState {
    pub profile: Option<String>,
    pub review: Option<CsvImportReview>,
    pub inserted: Option<usize>,
    pending: Option<Pending>,
    epoch: u32,
    next_epoch: u32,
}

impl NativeCsvState {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
}

impl AppState {

    pub(crate) fn pick_csv_profile(&mut self, id: &str) {
        if self.tools.import_step == 1 && !self.tools.native_csv.busy() {
            self.tools.native_csv.profile = Some(id.to_owned());
            self.tools.import_error = None;
        }
    }

    pub(crate) fn start_csv_review(&mut self) {
        if self.tools.import_step != 1 || self.tools.native_csv.busy() {
            return;
        }
        let Some(connection_id) = self.tools.native_csv.profile.clone() else {
            self.tools.import_error = Some("Choose a saved SQLite target connection.".into());
            return;
        };
        let choice = CsvImportChoice {
            connection_id,
            source_path: self.tools.import_source.text.trim().to_owned(),
            table: self.tools.import_target.text.trim().to_owned(),
            options: datazen_ui_api::CsvParseOptions {
                delimiter: ",".into(),
                ..Default::default()
            },
            bound_table: None,
            encoding: "utf-8".into(),
            sheet: None,
        };
        self.tools.native_csv.epoch = self.tools.next_csv_epoch();
        self.tools.native_csv.pending = Some(Pending::Review);
        self.tools.native_csv.review = None;
        self.tools.import_step = 2;
        self.tools.import_error = None;
        let epoch = self.tools.native_csv.epoch;
        if !self
            .desktop
            .begin_job(AdapterJob::ReviewNativeCsv { epoch, choice })
        {
            self.csv_reviewed(epoch, Err("Cannot start the CSV preview.".into()));
        }
    }

    pub(crate) fn csv_reviewed(&mut self, epoch: u32, result: Result<CsvImportReview, String>) {
        if self.tools.native_csv.epoch != epoch || self.tools.native_csv.pending != Some(Pending::Review) {
            return;
        }
        self.tools.native_csv.pending = None;
        match result {
            Ok(review) => self.tools.native_csv.review = Some(review),
            Err(error) => {
                self.tools.import_error = Some(error);
                self.tools.import_step = 1;
            }
        }
    }

    pub(crate) fn cancel_csv_review(&mut self) {
        if !self.tools.native_csv.busy() && self.tools.import_step == 2 {
            self.tools.native_csv.review = None;
            self.tools.import_error = None;
            self.tools.import_step = 1;
        }
    }

    pub(crate) fn append_reviewed_csv(&mut self) {
        if self.tools.native_csv.busy() || self.tools.import_step != 2 {
            return;
        }
        let Some(review) = self.tools.native_csv.review.take() else {
            return;
        };
        self.tools.native_csv.epoch = self.tools.next_csv_epoch();
        self.tools.native_csv.pending = Some(Pending::Append);
        let epoch = self.tools.native_csv.epoch;
        if !self.desktop.begin_job(AdapterJob::AppendNativeCsv {
            epoch,
            review,
            write: None,
        }) {
            self.csv_appended(epoch, Err("Cannot start the CSV import.".into()));
        }
    }

    pub(crate) fn csv_appended(
        &mut self,
        epoch: u32,
        result: Result<datazen_ui_api::ImportRunResult, String>,
    ) {
        if self.tools.native_csv.epoch != epoch || self.tools.native_csv.pending != Some(Pending::Append) {
            return;
        }
        self.tools.native_csv.pending = None;
        match result.and_then(|report| {
            if report.status == datazen_ui_api::ImportFinalStatus::Completed {
                Ok(report.committed_rows)
            } else {
                Err(report
                    .stopped_by
                    .map_or_else(|| "CSV import cancelled.".into(), |error| error.message))
            }
        }) {
            Ok(inserted) => {
                self.tools.native_csv.inserted = Some(inserted);
                self.tools.import_step = 3;
            }
            Err(error) => {
                self.tools.import_step = 1;
                self.tools.import_error = Some(error);
            }
        }
    }
}

impl crate::state_def::ToolsStore {
    pub(crate) fn next_csv_epoch(&mut self) -> u32 {
        self.native_csv.next_epoch = self.native_csv.next_epoch.wrapping_add(1);
        self.native_csv.next_epoch
    }

    pub(crate) fn restart_csv_import(&mut self) {
        if !self.native_csv.busy() {
            self.native_csv.inserted = None;
            self.native_csv.profile = None;
            self.import_source = rune::TextEdit::new(String::new());
            self.import_target = rune::TextEdit::new(String::new());
            self.import_error = None;
            self.import_step = 0;
        }
    }
}
