use super::ENGINE;
use datazen_driver_api::DriverError;
use datazen_ui_api::native_kv::KvStreamGroup;
use serde_json::Value;

pub(super) fn read_error(error: DriverError) -> String {
    if datazen_driver_bundle::key_value::inspection::denied(&error) {
        format!("{ENGINE} denied permission to read stream groups.")
    } else {
        format!("Could not read {ENGINE} stream groups.")
    }
}

pub(super) fn decode(data: Value) -> Result<Vec<KvStreamGroup>, String> {
    let rows: Vec<KvStreamGroup> = serde_json::from_value(data)
        .map_err(|_| format!("{ENGINE} returned invalid stream groups."))?;
    if rows.len() > 1024 {
        return Err("Too many stream groups to display (limit 1024).".into());
    }
    Ok(rows)
}
