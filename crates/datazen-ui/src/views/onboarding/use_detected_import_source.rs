

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ImportApp {
        Dbx => "dbx",
        Navicat => "navicat",
        Datagrip => "datagrip",
        Dbeaver => "dbeaver",
        Tableplus => "tableplus",
    }
    pub fn source_id;
}

pub const IMPORT_APP_ORDER: [ImportApp; 5] = [
    ImportApp::Dbeaver,
    ImportApp::Datagrip,
    ImportApp::Navicat,
    ImportApp::Tableplus,
    ImportApp::Dbx,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportProbe {
    Rejected,
    Fulfilled { found: bool },
}

impl ImportProbe {
    fn is_hit(self) -> bool {
        matches!(self, ImportProbe::Fulfilled { found: true })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedImportSource {
    detected_apps: Vec<ImportApp>,
    loading: bool,
    round: u32,
}

impl DetectedImportSource {
    pub fn new(enabled: bool) -> Self {
        Self {
            detected_apps: Vec::new(),
            loading: enabled,
            round: 0,
        }
    }

    pub fn resync_detection(&mut self, enabled: bool) -> u32 {
        self.round += 1;
        if enabled {
            self.loading = true;
        } else {
            self.detected_apps.clear();
            self.loading = false;
        }
        self.round
    }

    pub fn report_probes(&mut self, round: u32, results: &[ImportProbe]) {
        if round != self.round {
            return;
        }
        self.detected_apps = probe_hits(results);
        self.loading = false;
    }

    pub fn detected(&self) -> Option<ImportApp> {
        self.detected_apps.first().copied()
    }

    pub fn detected_apps(&self) -> &[ImportApp] {
        &self.detected_apps
    }

    pub fn loading(&self) -> bool {
        self.loading
    }
}

impl Default for DetectedImportSource {
    fn default() -> Self {
        Self::new(true)
    }
}

fn probe_hits(results: &[ImportProbe]) -> Vec<ImportApp> {
    IMPORT_APP_ORDER
        .iter()
        .enumerate()
        .filter(|&(i, _)| results.get(i).is_some_and(|probe| probe.is_hit()))
        .map(|(_, app)| *app)
        .collect()
}

#[doc(hidden)]
pub mod tests {
    use super::*;

    use crate::views::onboarding::onboarding_wizard::{ImportSource, OnboardingWizard};


    #[test]
    fn import_app_order_is_the_pre_check_order() {
        assert_eq!(
            IMPORT_APP_ORDER,
            [
                ImportApp::Dbeaver,
                ImportApp::Datagrip,
                ImportApp::Navicat,
                ImportApp::Tableplus,
                ImportApp::Dbx,
            ]
        );
    }

    #[test]
    fn source_ids_are_the_react_literals() {
        assert_eq!(ImportApp::Dbx.source_id(), "dbx");
        assert_eq!(ImportApp::Navicat.source_id(), "navicat");
        assert_eq!(ImportApp::Datagrip.source_id(), "datagrip");
        assert_eq!(ImportApp::Dbeaver.source_id(), "dbeaver");
        assert_eq!(ImportApp::Tableplus.source_id(), "tableplus");
    }


    #[test]
    fn mounts_empty_and_loading_when_enabled() {
        let hook = DetectedImportSource::new(true);
        assert_eq!(hook.detected_apps(), &[]);
        assert_eq!(hook.detected(), None);
        assert!(hook.loading());
        assert_eq!(
            DetectedImportSource::default(),
            DetectedImportSource::new(true)
        );
    }

    #[test]
    fn mounts_settled_when_disabled() {
        let hook = DetectedImportSource::new(false);
        assert_eq!(hook.detected_apps(), &[]);
        assert_eq!(hook.detected(), None);
        assert!(!hook.loading());
    }


    #[test]
    fn only_fulfilled_and_found_probes_are_hits_in_order() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(
            round,
            &[
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: false },
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
            ],
        );
        assert_eq!(
            hook.detected_apps(),
            &[ImportApp::Dbeaver, ImportApp::Tableplus]
        );
        assert_eq!(
            hook.detected(),
            Some(ImportApp::Dbeaver),
            "the first in ORDER wins"
        );
        assert!(!hook.loading(), "the finally ends loading");
    }

    #[test]
    fn every_probe_failing_degrades_to_nothing_detected() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(round, &[ImportProbe::Rejected; 5]);
        assert_eq!(hook.detected_apps(), &[]);
        assert_eq!(hook.detected(), None);
        assert!(!hook.loading());
    }

    #[test]
    fn a_missing_report_entry_is_not_a_hit() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(round, &[ImportProbe::Fulfilled { found: true }]);
        assert_eq!(hook.detected_apps(), &[ImportApp::Dbeaver]);
        assert_eq!(hook.detected(), Some(ImportApp::Dbeaver));
    }


    #[test]
    fn disabling_clears_the_hits_and_ends_loading() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(round, &[ImportProbe::Fulfilled { found: true }; 5]);
        assert_eq!(hook.detected_apps().len(), 5);
        hook.resync_detection(false);
        assert_eq!(hook.detected_apps(), &[], "setDetectedApps([])");
        assert_eq!(hook.detected(), None);
        assert!(!hook.loading(), "setLoading(false)");
    }

    #[test]
    fn an_enabled_round_re_arms_loading_without_clearing_reported_hits() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(round, &[ImportProbe::Fulfilled { found: true }; 5]);
        assert!(!hook.loading());
        hook.resync_detection(true);
        assert!(hook.loading(), "setLoading(true)");
        assert_eq!(
            hook.detected_apps().len(),
            5,
            "the enabled branch does not clear"
        );
        assert_eq!(hook.detected(), Some(ImportApp::Dbeaver));
    }


    #[test]
    fn a_stale_round_report_is_dropped_whole() {
        let mut hook = DetectedImportSource::new(true);
        let first = hook.resync_detection(true);
        hook.resync_detection(false);
        hook.report_probes(first, &[ImportProbe::Fulfilled { found: true }; 5]);
        assert_eq!(hook.detected_apps(), &[], "the stale hits do not land");
        assert!(!hook.loading(), "the stale finally does not land");

        let second = hook.resync_detection(true);
        assert!(hook.loading());
        hook.report_probes(
            second,
            &[
                ImportProbe::Rejected,
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
                ImportProbe::Rejected,
            ],
        );
        assert_eq!(hook.detected(), Some(ImportApp::Navicat));
        assert!(!hook.loading());
    }

    #[test]
    fn a_stale_report_after_re_enabling_keeps_the_new_round_pending() {
        let mut hook = DetectedImportSource::new(true);
        let first = hook.resync_detection(true);
        let second = hook.resync_detection(true);
        hook.report_probes(first, &[ImportProbe::Fulfilled { found: true }; 5]);
        assert_eq!(
            hook.detected_apps(),
            &[],
            "the stale round's hits do not land"
        );
        assert!(hook.loading(), "the new round is still pending");
        hook.report_probes(second, &[ImportProbe::Fulfilled { found: false }; 5]);
        assert_eq!(hook.detected_apps(), &[]);
        assert!(!hook.loading());
    }


    #[test]
    fn detected_feeds_the_wizard_resync_seam() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        let mut wizard = OnboardingWizard::<()>::new();
        assert_eq!(
            wizard.import_source(),
            ImportSource::File,
            "useState('file')"
        );
        wizard.resync_detected(hook.detected());
        assert_eq!(wizard.import_source(), ImportSource::File);
        hook.report_probes(
            round,
            &[
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
            ],
        );
        wizard.resync_detected(hook.detected());
        assert_eq!(
            wizard.import_source(),
            ImportSource::App(ImportApp::Dbeaver),
            "the first detected client wins"
        );
    }

    #[test]
    fn detected_apps_feed_the_import_step_checkmark_list() {
        let mut hook = DetectedImportSource::new(true);
        let round = hook.resync_detection(true);
        hook.report_probes(
            round,
            &[
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: true },
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: true },
            ],
        );
        let fed: Vec<ImportApp> = hook.detected_apps().to_vec();
        assert_eq!(
            fed,
            [ImportApp::Dbeaver, ImportApp::Navicat, ImportApp::Dbx]
        );
        assert_eq!(hook.detected(), Some(ImportApp::Dbeaver));
    }
}
