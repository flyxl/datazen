/// The sqlite driver, resolved through the host's static registry.
pub(crate) fn sqlite_driver() -> std::sync::Arc<dyn datazen_driver_api::DatabaseDriver> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the helper runtime starts");
    runtime.block_on(async {
        super::host_registry()
            .get(&"sqlite".into())
            .await
            .expect("the sqlite driver is linked into the host")
    })
}
