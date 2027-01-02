
use crate::i18n::t;

const PRESET_GROUP_KEYS: [(&str, &str); 3] = [
    ("production", "newConn.groupProd"),
    ("development", "newConn.groupDev"),
    ("testing", "newConn.groupTest"),
];

pub fn format_group_label(key: &str) -> String {
    for (preset, i18n_key) in PRESET_GROUP_KEYS {
        if key == preset {
            return t(i18n_key).to_owned();
        }
    }
    key.to_owned()
}
