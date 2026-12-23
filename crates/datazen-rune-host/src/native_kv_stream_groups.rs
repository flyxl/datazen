use datazen_driver_api::DriverError;
use datazen_ui_api::native_kv::KvStreamGroup;
use serde_json::Value;

pub(super) fn read_error(error: DriverError) -> String {
    match error {
        DriverError::QueryFailed(message) if message.starts_with("NOPERM: ") => {
            "Redis denied permission to read stream groups."
        }
        _ => "Could not read Redis stream groups.",
    }
    .into()
}

pub(super) fn decode(data: Value) -> Result<Vec<KvStreamGroup>, String> {
    let rows: Vec<KvStreamGroup> =
        serde_json::from_value(data).map_err(|_| "Redis returned invalid stream groups.")?;
    if rows.len() > 1024 {
        return Err("Too many stream groups to display (limit 1024).".into());
    }
    Ok(rows)
}
