//! Keep a reviewed connection bound at the execution backend's final reads.
use std::sync::Mutex;

use datazen::execution::runtime::connection::ProviderError;
use datazen_driver_api::ConnectionConfig;
use sha2::{Digest, Sha256};

pub(crate) fn fingerprint(config: &ConnectionConfig) -> Result<[u8; 32], ProviderError> {
    let bytes = serde_json::to_vec(config).map_err(|_| unavailable())?;
    Ok(Sha256::digest(bytes).into())
}

#[derive(Default)]
pub(crate) struct ProfileReview {
    active: Mutex<Option<(String, [u8; 32])>>,
}

impl ProfileReview {
    pub(crate) fn pin(
        &self,
        connection: &str,
        digest: [u8; 32],
    ) -> Result<ReviewedProfile<'_>, ProviderError> {
        let mut active = self.active.lock().map_err(|_| unavailable())?;
        if active.is_some() {
            return Err(unavailable());
        }
        *active = Some((connection.to_owned(), digest));
        Ok(ReviewedProfile(self))
    }

    pub(super) fn check(&self, config: &ConnectionConfig) -> Result<(), ProviderError> {
        let active = self.active.lock().map_err(|_| unavailable())?;
        if let Some((_, digest)) = active.as_ref().filter(|(id, _)| id == &config.id) {
            if fingerprint(config)? != *digest {
                return Err(unavailable());
            }
        }
        Ok(())
    }
}

pub(crate) struct ReviewedProfile<'a>(&'a ProfileReview);

impl Drop for ReviewedProfile<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.active.lock() {
            *active = None;
        }
    }
}

fn unavailable() -> ProviderError {
    ProviderError::HostRejected("The reviewed connection configuration is unavailable.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;

    #[test]
    fn the_backend_refuses_a_replaced_review_target_until_the_review_ends() {
        let review = ProfileReview::default();
        let original = sqlite_config("reviewed", Some("original.sqlite".into()));
        let mut replacement = original.clone();
        replacement.database = Some("replacement.sqlite".into());
        let unrelated = sqlite_config("unrelated", Some("unrelated.sqlite".into()));

        let pin = review
            .pin(&original.id, fingerprint(&original).unwrap())
            .unwrap();
        assert!(review.check(&original).is_ok());
        assert!(review.check(&replacement).is_err());
        assert!(review.check(&unrelated).is_ok());
        drop(pin);
        assert!(review.check(&replacement).is_ok());
    }
}
