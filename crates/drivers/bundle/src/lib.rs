//! The static driver selection and its optional services. Only this layer
//! links concrete engines. Factories retain their original shared providers.
use datazen_driver_api::DatabaseDriverFactory;

pub mod file;
pub mod operations;
pub mod settings;
pub use datazen_driver_redis::profile as key_value;

pub fn factories() -> impl Iterator<Item = &'static dyn DatabaseDriverFactory> {
    let factories = datazen_driver_sqlite::factories()
        .into_iter()
        .chain(datazen_driver_postgres::factories())
        .chain(datazen_driver_mysql::factories())
        .chain(datazen_driver_redis::factories());
    #[cfg(feature = "documents")]
    let factories = factories.chain(datazen_driver_mongodb::factories());
    factories
}

/// Optional integration harnesses own both their CLI names and argument parsing.
pub fn try_run_fixture() -> bool {
    #[cfg(feature = "kv-fixture")]
    {
        let mut args = std::env::args().skip(1);
        if args.next().as_deref() == Some("--redis-driver-fixture") {
            datazen_driver_redis::e2e_fixture::run_cli(args);
            return true;
        }
    }
    false
}
