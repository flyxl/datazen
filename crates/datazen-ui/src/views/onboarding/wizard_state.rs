
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    S0,
    S1,
    S2,
    S3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Manual,
    Import,
    Sample,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported: u32,
    pub overwritten: u32,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WizardState {
    pub step: Step,
    pub entry: Entry,
    pub import_result: Option<ImportSummary>,
    pub sample_path: Option<String>,
    pub connection_name: Option<String>,
    pub ai_label: Option<String>,
    pub ai_configured: bool,
}

impl WizardState {
    pub fn initial() -> Self {
        Self {
            step: Step::S0,
            entry: Entry::Manual,
            import_result: None,
            sample_path: None,
            connection_name: None,
            ai_label: None,
            ai_configured: false,
        }
    }

    pub fn imported_count(&self) -> u32 {
        imported_count(self.import_result.as_ref())
    }

    pub fn can_leave_step_one(&self) -> bool {
        match self.entry {
            Entry::Import => self.imported_count() > 0,
            Entry::Sample => self.sample_path.as_deref().map_or(false, |p| !p.is_empty()),
            Entry::Manual => true,
        }
    }

    pub fn can_continue_from_step_one(&self) -> bool {
        self.entry != Entry::Manual && self.can_leave_step_one()
    }

    pub fn connection_summary(&self) -> ConnectionSummary {
        connection_summary(
            self.entry,
            self.import_result.as_ref(),
            self.connection_name.as_deref(),
        )
    }
}

impl Default for WizardState {
    fn default() -> Self {
        Self::initial()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizardAction {
    EnterManual,
    EnterImport,
    EnterSample,
    ImportSuccess {
        result: ImportSummary,
    },
    SampleReady {
        path: String,
        connection_name: String,
    },
    SampleFailed,
    SaveSuccess {
        connection_name: String,
    },
    Continue,
    Finish {
        ai_label: Option<String>,
    },
    Skip,
    Back,
}

pub fn wizard_reducer(state: &WizardState, action: &WizardAction) -> WizardState {
    let mut next = state.clone();
    match action {
        WizardAction::EnterManual => {
            next.step = Step::S1;
            next.entry = Entry::Manual;
        }
        WizardAction::EnterImport => {
            next.step = Step::S1;
            next.entry = Entry::Import;
        }
        WizardAction::EnterSample => {
            next.step = Step::S1;
            next.entry = Entry::Sample;
        }
        WizardAction::ImportSuccess { result } => {
            next.entry = Entry::Import;
            next.import_result = Some(result.clone());
        }
        WizardAction::SampleReady {
            path,
            connection_name,
        } => {
            if state.entry == Entry::Sample
                && state.sample_path.as_deref() == Some(path.as_str())
                && state.connection_name.as_deref() == Some(connection_name.as_str())
            {
                return next;
            }
            next.entry = Entry::Sample;
            next.sample_path = Some(path.clone());
            next.connection_name = Some(connection_name.clone());
        }
        WizardAction::SampleFailed => {
            next.entry = Entry::Sample;
            next.sample_path = None;
        }
        WizardAction::SaveSuccess { connection_name } => {
            next.connection_name = Some(connection_name.clone());
            next.step = Step::S2;
        }
        WizardAction::Continue => {
            if state.step != Step::S1 || !state.can_continue_from_step_one() {
                return next;
            }
            next.step = Step::S2;
        }
        WizardAction::Finish { ai_label } => {
            next.step = Step::S3;
            next.ai_label = ai_label.clone();
            next.ai_configured = ai_label.is_some();
        }
        WizardAction::Skip => {
            next.step = Step::S3;
            next.ai_label = None;
            next.ai_configured = false;
        }
        WizardAction::Back => {
            if state.step == Step::S2 {
                next.step = Step::S1;
            } else if state.step == Step::S1 {
                next.step = Step::S0;
            }
        }
    }
    next
}

pub fn step_index_for(step: Step) -> u8 {
    match step {
        Step::S1 => 1,
        Step::S2 => 2,
        Step::S0 | Step::S3 => 0,
    }
}

pub fn step_label_key(step: Step) -> &'static str {
    if step == Step::S2 {
        "onboarding.s2.stepLabel"
    } else {
        "onboarding.s1.stepLabel"
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionSummary {
    Imported {
        imported: u32,
        overwritten: u32,
        source: String,
    },
    Connection {
        name: String,
    },
    None,
}

pub fn imported_count(import_result: Option<&ImportSummary>) -> u32 {
    import_result.map_or(0, |r| r.imported + r.overwritten)
}

pub fn connection_summary(
    entry: Entry,
    import_result: Option<&ImportSummary>,
    connection_name: Option<&str>,
) -> ConnectionSummary {
    if entry == Entry::Import && imported_count(import_result) > 0 {
        return ConnectionSummary::Imported {
            imported: import_result.map_or(0, |r| r.imported),
            overwritten: import_result.map_or(0, |r| r.overwritten),
            source: import_result.map_or_else(String::new, |r| r.source.clone()),
        };
    }
    if let Some(name) = connection_name {
        return ConnectionSummary::Connection {
            name: name.to_owned(),
        };
    }
    ConnectionSummary::None
}

#[doc(hidden)]
pub mod tests {
    use super::*;

    fn at_step_one(entry: Entry) -> WizardState {
        WizardState {
            step: Step::S1,
            entry,
            ..WizardState::initial()
        }
    }

    fn summary(imported: u32, overwritten: u32, source: &str) -> ImportSummary {
        ImportSummary {
            imported,
            overwritten,
            source: source.to_owned(),
        }
    }


    #[test]
    fn s0_to_s1_manual_via_enter_manual() {
        let next = wizard_reducer(&WizardState::initial(), &WizardAction::EnterManual);
        assert_eq!(next.step, Step::S1);
        assert_eq!(next.entry, Entry::Manual);
    }

    #[test]
    fn s0_to_s1_import_via_enter_import() {
        let next = wizard_reducer(&WizardState::initial(), &WizardAction::EnterImport);
        assert_eq!(next.step, Step::S1);
        assert_eq!(next.entry, Entry::Import);
    }

    #[test]
    fn s0_to_s1_sample_via_enter_sample() {
        let next = wizard_reducer(&WizardState::initial(), &WizardAction::EnterSample);
        assert_eq!(next.step, Step::S1);
        assert_eq!(next.entry, Entry::Sample);
    }


    #[test]
    fn every_entry_reaches_s2_before_s3_and_finish_configures_ai() {
        for entry in [Entry::Manual, Entry::Import, Entry::Sample] {
            let mut state = at_step_one(entry);
            state = match entry {
                Entry::Manual => wizard_reducer(
                    &state,
                    &WizardAction::SaveSuccess {
                        connection_name: "Prod".to_owned(),
                    },
                ),
                Entry::Import => wizard_reducer(
                    &state,
                    &WizardAction::ImportSuccess {
                        result: summary(3, 0, "DBeaver"),
                    },
                ),
                Entry::Sample => wizard_reducer(
                    &state,
                    &WizardAction::SampleReady {
                        path: "/tmp/playground.db".to_owned(),
                        connection_name: "Sample Playground".to_owned(),
                    },
                ),
            };
            if entry != Entry::Manual {
                assert_eq!(state.step, Step::S1);
                state = wizard_reducer(&state, &WizardAction::Continue);
            }
            assert_eq!(state.step, Step::S2);

            state = wizard_reducer(
                &state,
                &WizardAction::Finish {
                    ai_label: Some("OpenAI".to_owned()),
                },
            );
            assert_eq!(state.step, Step::S3);
            assert!(state.ai_configured);
        }
    }

    #[test]
    fn manual_entry_advances_to_s2_only_through_save_success() {
        let state = at_step_one(Entry::Manual);
        assert!(!state.can_continue_from_step_one());
        assert_eq!(
            wizard_reducer(&state, &WizardAction::Continue).step,
            Step::S1
        );
        assert_eq!(
            wizard_reducer(
                &state,
                &WizardAction::SaveSuccess {
                    connection_name: "Prod".to_owned()
                }
            )
            .step,
            Step::S2
        );
    }


    #[test]
    fn manual_is_complete_once_the_connection_is_saved() {
        let state = WizardState {
            entry: Entry::Manual,
            ..WizardState::initial()
        };
        assert!(state.can_leave_step_one());
    }

    #[test]
    fn import_needs_at_least_one_written_connection() {
        assert!(!at_step_one(Entry::Import).can_leave_step_one());
        let empty = WizardState {
            import_result: Some(summary(0, 0, "DBeaver")),
            ..at_step_one(Entry::Import)
        };
        assert!(!empty.can_leave_step_one());
        let fresh = WizardState {
            import_result: Some(summary(2, 0, "DBeaver")),
            ..at_step_one(Entry::Import)
        };
        assert!(fresh.can_leave_step_one());
        let reimport = WizardState {
            import_result: Some(summary(0, 3, "DataZen")),
            ..at_step_one(Entry::Import)
        };
        assert!(reimport.can_leave_step_one());
    }

    #[test]
    fn sample_needs_a_seeded_database() {
        assert!(!at_step_one(Entry::Sample).can_leave_step_one());
        let seeded = WizardState {
            sample_path: Some("/tmp/playground.db".to_owned()),
            ..at_step_one(Entry::Sample)
        };
        assert!(seeded.can_leave_step_one());
    }

    #[test]
    fn continue_is_a_no_op_while_step_one_is_incomplete() {
        let state = at_step_one(Entry::Import);
        assert_eq!(
            wizard_reducer(&state, &WizardAction::Continue).step,
            Step::S1
        );
    }


    #[test]
    fn back_from_s1_lands_on_s0_and_back_from_s2_on_s1_for_any_entry() {
        assert_eq!(
            wizard_reducer(&at_step_one(Entry::Manual), &WizardAction::Back).step,
            Step::S0
        );
        for entry in [Entry::Manual, Entry::Import, Entry::Sample] {
            let s2 = WizardState {
                step: Step::S2,
                entry,
                ..WizardState::initial()
            };
            assert_eq!(wizard_reducer(&s2, &WizardAction::Back).step, Step::S1);
        }
    }

    #[test]
    fn skip_from_any_step_lands_on_s3_with_ai_unconfigured() {
        for step in [Step::S0, Step::S1, Step::S2] {
            let next = wizard_reducer(
                &WizardState {
                    step,
                    ..WizardState::initial()
                },
                &WizardAction::Skip,
            );
            assert_eq!(next.step, Step::S3);
            assert!(!next.ai_configured);
            assert_eq!(next.ai_label, None);
        }
    }

    #[test]
    fn back_is_a_no_op_on_s0_and_s3() {
        assert_eq!(
            wizard_reducer(&WizardState::initial(), &WizardAction::Back).step,
            Step::S0
        );
        let s3 = WizardState {
            step: Step::S3,
            entry: Entry::Sample,
            ..WizardState::initial()
        };
        assert_eq!(wizard_reducer(&s3, &WizardAction::Back).step, Step::S3);
    }


    #[test]
    fn numbers_step_1_and_2_and_hides_the_indicator_elsewhere() {
        assert_eq!(step_index_for(Step::S0), 0);
        assert_eq!(step_index_for(Step::S1), 1);
        assert_eq!(step_index_for(Step::S2), 2);
        assert_eq!(step_index_for(Step::S3), 0);
        assert_eq!(step_label_key(Step::S1), "onboarding.s1.stepLabel");
        assert_eq!(step_label_key(Step::S2), "onboarding.s2.stepLabel");
    }


    #[test]
    fn connection_summary_reports_imports_connections_and_nothing() {
        let imported = WizardState {
            entry: Entry::Import,
            import_result: Some(summary(4, 1, "DBeaver JSON")),
            ..WizardState::initial()
        };
        assert_eq!(
            imported.connection_summary(),
            ConnectionSummary::Imported {
                imported: 4,
                overwritten: 1,
                source: "DBeaver JSON".to_owned()
            }
        );
        let manual = WizardState {
            entry: Entry::Manual,
            connection_name: Some("Prod".to_owned()),
            ..WizardState::initial()
        };
        assert_eq!(
            manual.connection_summary(),
            ConnectionSummary::Connection {
                name: "Prod".to_owned()
            }
        );
        let bare = WizardState {
            entry: Entry::Sample,
            ..WizardState::initial()
        };
        assert_eq!(bare.connection_summary(), ConnectionSummary::None);
    }


    #[test]
    fn import_entry_runs_the_whole_wizard() {
        let mut state = WizardState::initial();

        state = wizard_reducer(&state, &WizardAction::EnterImport);
        assert_eq!(state.step, Step::S1);
        assert!(!state.can_leave_step_one());

        state = wizard_reducer(
            &state,
            &WizardAction::ImportSuccess {
                result: summary(6, 0, "TablePlus"),
            },
        );
        assert_eq!(state.step, Step::S1);
        assert!(state.can_leave_step_one());

        state = wizard_reducer(&state, &WizardAction::Continue);
        assert_eq!(state.step, Step::S2);

        state = wizard_reducer(
            &state,
            &WizardAction::Finish {
                ai_label: Some("DeepSeek".to_owned()),
            },
        );
        assert_eq!(state.step, Step::S3);
        assert_eq!(
            state.connection_summary(),
            ConnectionSummary::Imported {
                imported: 6,
                overwritten: 0,
                source: "TablePlus".to_owned()
            }
        );
    }

    #[test]
    fn sample_entry_seeds_then_still_configures_ai() {
        let mut state = WizardState::initial();

        state = wizard_reducer(&state, &WizardAction::EnterSample);
        assert_eq!(state.step, Step::S1);
        state = wizard_reducer(&state, &WizardAction::SampleFailed);
        assert!(!state.can_leave_step_one());

        state = wizard_reducer(
            &state,
            &WizardAction::SampleReady {
                path: "/data/sample/playground.db".to_owned(),
                connection_name: "Sample Playground".to_owned(),
            },
        );
        assert!(state.can_leave_step_one());

        state = wizard_reducer(&state, &WizardAction::Continue);
        assert_eq!(state.step, Step::S2);

        state = wizard_reducer(&state, &WizardAction::Skip);
        assert_eq!(state.step, Step::S3);
        assert_eq!(
            state.connection_summary(),
            ConnectionSummary::Connection {
                name: "Sample Playground".to_owned()
            }
        );
    }


    #[test]
    fn sample_ready_is_idempotent_for_the_same_payload() {
        let ready = WizardAction::SampleReady {
            path: "/data/sample/playground.db".to_owned(),
            connection_name: "Sample Playground".to_owned(),
        };
        let mut state = wizard_reducer(
            &wizard_reducer(&WizardState::initial(), &WizardAction::EnterSample),
            &ready,
        );
        let reported_twice = wizard_reducer(&state, &ready);
        assert_eq!(reported_twice, state, "a repeat report changes nothing");
        state = wizard_reducer(
            &state,
            &WizardAction::SampleReady {
                path: "/data/sample/other.db".to_owned(),
                connection_name: "Sample Playground".to_owned(),
            },
        );
        assert_eq!(state.sample_path.as_deref(), Some("/data/sample/other.db"));
    }

    #[test]
    fn sample_failed_clears_the_seeded_path_but_keeps_the_connection_name() {
        let mut state = wizard_reducer(
            &wizard_reducer(&WizardState::initial(), &WizardAction::EnterSample),
            &WizardAction::SampleReady {
                path: "/data/sample/playground.db".to_owned(),
                connection_name: "Sample Playground".to_owned(),
            },
        );
        assert!(state.can_leave_step_one());
        state = wizard_reducer(&state, &WizardAction::SampleFailed);
        assert_eq!(
            state.sample_path, None,
            "the path is cleared — step 1 locks again"
        );
        assert!(!state.can_leave_step_one());
        assert_eq!(state.connection_name.as_deref(), Some("Sample Playground"));
    }

    #[test]
    fn finish_without_a_label_leaves_ai_unconfigured() {
        let state = wizard_reducer(
            &WizardState {
                step: Step::S2,
                ..WizardState::initial()
            },
            &WizardAction::Finish { ai_label: None },
        );
        assert_eq!(state.step, Step::S3);
        assert_eq!(state.ai_label, None);
        assert!(!state.ai_configured);
    }

    #[test]
    fn the_initial_state_is_the_default_and_starts_locked() {
        assert_eq!(WizardState::initial(), WizardState::default());
        let initial = WizardState::initial();
        assert_eq!(initial.step, Step::S0);
        assert_eq!(initial.entry, Entry::Manual);
        assert_eq!(initial.imported_count(), 0);
        assert!(!initial.can_continue_from_step_one());
        assert_eq!(initial.connection_summary(), ConnectionSummary::None);
    }
}
