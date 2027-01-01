use super::*;
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, TablePage};
use serde_json::json;

struct RecordingHost {
    updates: Vec<NativeValuePresentationUpdate>,
    fail: bool,
}
datazen_ui_api::default_desktop_ports!(RecordingHost, except PreferencesPort);

impl datazen_ui_api::ports::ConnectionPort for RecordingHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}
impl datazen_ui_api::ports::TablePort for RecordingHost {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused".into())
    }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}
impl datazen_ui_api::ports::PreferencesPort for RecordingHost {
    fn update_native_value_presentation_settings(
        &mut self,
        update: NativeValuePresentationUpdate,
    ) -> Result<Value, String> {
        self.updates.push(update);
        if self.fail {
            Err("write refused".into())
        } else {
            Ok(json!({"receipt": "actual edited path"}))
        }
    }
}
impl DesktopAdapter for RecordingHost {}

#[test]
fn actual_native_save_sends_only_one_validated_override_and_preserves_noop_failure_and_inherit() {
    let source = ColumnSource {
        connection_id: "connection-1".into(),
        database: Some("".into()),
        namespace: None,
        table: "Orders".into(),
    };
    let mut stored =
        crate::support::value_presentation::settings::default_value_presentation_settings();
    let mut session = ColumnPresentationSession::new();
    let mut host = RecordingHost {
        updates: vec![],
        fail: false,
    };
    let key = crate::support::value_presentation::presentation_plan::column_override_key(
        &ColumnSourceBase {
            connection_id: &source.connection_id,
            database: source.database.as_deref(),
            namespace: None,
            table: &source.table,
        }
        .with_column("CreatedAt"),
    );
    assert_eq!(
        save(
            &mut host,
            &mut session,
            &stored,
            &source,
            "CreatedAt",
            &ColumnPresentationOverride::Inherit
        ),
        Ok(None)
    );
    assert!(host.updates.is_empty());
    let receipt = save(
        &mut host,
        &mut session,
        &stored,
        &source,
        "CreatedAt",
        &ColumnPresentationOverride::Raw,
    )
    .unwrap();
    assert_eq!(receipt, Some(json!({"receipt": "actual edited path"})));
    assert!(session.state().overrides.is_empty());
    assert_eq!(host.updates.len(), 1);
    let update = &host.updates[0];
    assert!(update.timestamp_renderer.is_none() && update.rules.is_none());
    assert_eq!(
        update.column_override.as_ref(),
        Some(&NativeColumnPresentationOverrideUpdate {
            connection_id: "connection-1".into(),
            database: Some("".into()),
            namespace: None,
            table: "Orders".into(),
            column: "CreatedAt".into(),
            override_value: Some(json!({"mode":"raw"})),
        })
    );
    host.fail = true;
    assert_eq!(
        save(
            &mut host,
            &mut session,
            &stored,
            &source,
            "CreatedAt",
            &ColumnPresentationOverride::Raw
        ),
        Err(SaveColumnOverrideReason::SaveFailed)
    );
    assert_eq!(
        session.state().overrides.get(&key),
        Some(&ColumnPresentationOverride::Raw)
    );
    // The saved value is now authoritative. Identical saves do not write and
    // they clear the optimistic entry left by the previous failed attempt.
    stored.column_overrides = Some([(key.clone(), ColumnPresentationOverride::Raw)].into());
    assert_eq!(
        save(
            &mut host,
            &mut session,
            &stored,
            &source,
            "CreatedAt",
            &ColumnPresentationOverride::Raw
        ),
        Ok(None)
    );
    assert!(session.state().overrides.is_empty());
    assert_eq!(host.updates.len(), 2);
    host.fail = false;
    assert!(save(
        &mut host,
        &mut session,
        &stored,
        &source,
        "CreatedAt",
        &ColumnPresentationOverride::Inherit
    )
    .is_ok());
    assert_eq!(host.updates.len(), 3);
    assert_eq!(
        host.updates[2]
            .column_override
            .as_ref()
            .unwrap()
            .override_value,
        None
    );
}
