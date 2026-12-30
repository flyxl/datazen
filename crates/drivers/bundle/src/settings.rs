//! Apply committed preferences only. A missing or unreadable document resets
//! process-wide permissions to the driver's safe defaults.
use serde_json::Value;

pub struct Field {
    pub label: &'static str,
    pub description: &'static str,
    pub key: &'static str,
    pub kind: Kind,
}

pub enum Kind {
    Boolean,
    Choice {
        default: &'static str,
        options: &'static [(&'static str, &'static str)],
    },
}

pub struct Section {
    pub driver_id: &'static str,
    pub label: &'static str,
    pub fields: &'static [Field],
}

const FLUSH: &str = "allowFlush";
pub const SECTIONS: &[Section] = &[Section {
    driver_id: datazen_driver_redis::SETTINGS_KEY,
    label: "Redis",
    fields: &[
        Field {
            key: FLUSH,
            label: "settings.extensions.native.flush",
            description: "settings.extensions.native.flushDescription",
            kind: Kind::Boolean,
        },
        Field {
            key: "clusterRouting",
            label: "settings.extensions.native.clusterRouting",
            description: "settings.extensions.native.clusterRoutingDescription",
            kind: Kind::Choice {
                default: "auto",
                options: &[
                    ("auto", "settings.extensions.native.clusterRoutingAuto"),
                    (
                        "pinnedNode",
                        "settings.extensions.native.clusterRoutingPinned",
                    ),
                ],
            },
        },
    ],
}];

/// Read the live permission independently of the stored settings document.
pub fn effective_boolean(driver: &str, key: &str) -> Option<bool> {
    match (driver, key) {
        (datazen_driver_redis::SETTINGS_KEY, FLUSH) => {
            Some(datazen_driver_redis::settings_allow_flush())
        }
        _ => None,
    }
}

pub fn initialize(settings: Option<&Value>) {
    let options = settings.and_then(|all| all.get(datazen_driver_redis::SETTINGS_KEY));
    datazen_driver_redis::set_settings_allow_flush(
        options
            .and_then(|d| d.get(FLUSH))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
}

pub fn committed(driver: &str, key: &str, value: &Value) {
    if driver == datazen_driver_redis::SETTINGS_KEY && key == FLUSH {
        datazen_driver_redis::set_settings_allow_flush(value.as_bool().unwrap_or(false));
    }
}
