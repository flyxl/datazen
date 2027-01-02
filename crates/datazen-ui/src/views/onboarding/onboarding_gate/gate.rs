
use super::state::OnboardingState;

pub fn should_show_onboarding(state: Option<&OnboardingState>) -> bool {
    let Some(state) = state else { return false };
    !state.completed
}

#[doc(hidden)]
pub mod tests {
    use super::super::state::{completed_onboarding_state, ONBOARDING_VERSION};
    use super::*;


    #[test]
    fn shows_the_journey_only_for_an_explicitly_unfinished_state() {
        let fresh = OnboardingState {
            completed: false,
            version: ONBOARDING_VERSION,
        };
        assert!(should_show_onboarding(Some(&fresh)));
    }

    #[test]
    fn never_shows_the_journey_for_upgrading_users() {
        assert!(!should_show_onboarding(None));
    }

    #[test]
    fn hides_the_journey_once_it_was_completed() {
        assert!(!should_show_onboarding(Some(&completed_onboarding_state())));
    }


    #[test]
    fn a_completed_state_from_an_older_revision_still_hides_the_journey() {
        let stale = OnboardingState {
            completed: true,
            version: ONBOARDING_VERSION - 1,
        };
        assert!(!should_show_onboarding(Some(&stale)));
    }

    #[test]
    fn an_unfinished_state_shows_the_journey_at_any_version() {
        let next = OnboardingState {
            completed: false,
            version: ONBOARDING_VERSION + 1,
        };
        assert!(should_show_onboarding(Some(&next)));
        let unversioned = OnboardingState {
            completed: false,
            version: 0,
        };
        assert!(should_show_onboarding(Some(&unversioned)));
    }
}
