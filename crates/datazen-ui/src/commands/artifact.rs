use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum ArtifactExportResponse {
    #[serde(rename = "cancelled")]
    Cancelled,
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
        assert_eq!(
            serde_json::to_value(&saved).unwrap_or_default(),
            serde_json::json!({
                "status": "saved",
                "artifactId": "artifact-1",
                "byteLength": 100,
            })
        );
        assert!(serde_json::from_value::<ArtifactExportResponse>(
            serde_json::json!({ "status": "nope" })
        )
        .is_err());
    }
}
