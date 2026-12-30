//! Receipt shared by the query artifact export controls.
use serde::{Deserialize, Serialize};

/// React `ArtifactExportResponse`: the Host's answer to the export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum ArtifactExportResponse {
    /// The native save dialog was cancelled — a normal exit, not an error.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// The artifact was written; `byteLength` is the Host's receipt detail.
    #[serde(rename = "saved")]
    #[serde(rename_all = "camelCase")]
    Saved {
        artifact_id: String,
        byte_length: u64,
    },
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn the_receipt_decodes_both_arms() {
        let cancelled: ArtifactExportResponse =
            serde_json::from_value(serde_json::json!({ "status": "cancelled" }))
                .expect("cancelled decodes");
        assert_eq!(cancelled, ArtifactExportResponse::Cancelled);
        let saved: ArtifactExportResponse = serde_json::from_value(serde_json::json!({
            "status": "saved",
            "artifactId": "artifact-1",
            "byteLength": 100,
        }))
        .expect("saved decodes");
        assert_eq!(
            saved,
            ArtifactExportResponse::Saved {
                artifact_id: "artifact-1".to_owned(),
                byte_length: 100
            }
        );
        // And serializes back (the host's own bridge direction).
        assert_eq!(
            serde_json::to_value(&saved).unwrap_or_default(),
            serde_json::json!({
                "status": "saved",
                "artifactId": "artifact-1",
                "byteLength": 100,
            })
        );
        // Anything else is a decode error, never a silent default.
        assert!(serde_json::from_value::<ArtifactExportResponse>(
            serde_json::json!({ "status": "nope" })
        )
        .is_err());
    }
}
