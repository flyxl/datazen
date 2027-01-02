//! Key-value reads and recent-overview state for an admitted activation.
use super::*;

pub(super) fn read_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_session: &Arc<Mutex<LiveSession>>,
    recent: &mut kv_recent::Recent,
    activation: Option<u32>,
    request: KvRead,
) -> HostAnswer {
    use datazen_ui_api::native_kv::KvReadKind;
    let result = match activation {
        Some(activation)
            if Some(activation)
                == retained_kv::activation(
                    worker_session,
                    &request.connection_id,
                    request.session_generation,
                ) =>
        {
            match &request.kind {
                KvReadKind::OverviewRecent(op) => Ok(KvReply::OverviewRecent(
                    recent.execute(&request, activation, op),
                )),
                KvReadKind::OverviewDetail { key } => {
                    recent.begin_detail();
                    let result = runtime.block_on(native_kv::read(worker_session, &request));
                    if let Ok(KvReply::Detail(detail)) = &result {
                        recent.observe(worker_session, &request, activation, key, detail);
                    }
                    result
                }
                KvReadKind::Detail { .. } => {
                    recent.begin_detail();
                    runtime.block_on(native_kv::read(worker_session, &request))
                }
                _ => runtime.block_on(native_kv::read(worker_session, &request)),
            }
        }
        _ => Err(format!(
            "This {} request belongs to an earlier activation.",
            "key-value"
        )),
    };
    Deliver(AdapterDelivery::KvRead { request, result })
}
