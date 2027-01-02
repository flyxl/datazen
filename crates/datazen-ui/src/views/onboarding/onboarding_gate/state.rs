
use serde::{Deserialize, Serialize};

pub const ONBOARDING_VERSION: i32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    pub completed: bool,
    pub version: i32,
}

pub fn completed_onboarding_state() -> OnboardingState {
    OnboardingState {
        completed: true,
        version: ONBOARDING_VERSION,
    }
}

#[doc(hidden)]
pub mod tests {
    use super::*;


    #[test]
    fn completed_state_stamps_the_current_journey_revision() {
        assert_eq!(
            completed_onboarding_state(),
            OnboardingState {
                completed: true,
                version: ONBOARDING_VERSION
            }
        );
    }

    #[test]
    fn completed_payload_serializes_to_the_settings_contract_shape() {
        let json = serde_json::to_string(&completed_onboarding_state()).unwrap();
        assert_eq!(json, r#"{"completed":true,"version":1}"#);
        assert_eq!(
            serde_json::from_str::<OnboardingState>(&json).unwrap(),
            completed_onboarding_state()
        );
    }

    #[test]
    fn fresh_install_materialization_loads_verbatim() {
        let state: OnboardingState =
            serde_json::from_str(r#"{"completed":false,"version":1}"#).unwrap();
        assert_eq!(
            state,
            OnboardingState {
                completed: false,
                version: ONBOARDING_VERSION
            }
        );
    }
}
