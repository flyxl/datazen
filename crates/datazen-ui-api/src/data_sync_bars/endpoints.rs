use super::TranslateFn;

pub const PATH_TEST_ID: &str = "data-sync-path";
pub const SUPPORTED_CLASS: &str = "text-fg-muted";
pub const UNSUPPORTED_CLASS: &str = "text-amber-600 dark:text-amber-400";
pub const EXPERIMENTAL_HINT_KEY: &str = "common.experimentalPairHint";
pub const EXPERIMENTAL_PAIR_KEY: &str = "common.experimentalPair";
pub const PATH_DIRECT_KEY: &str = "sync.pathDirect";
pub const PATH_IR_KEY: &str = "sync.pathIr";
pub const USE_TRANSFER_HINT_KEY: &str = "sync.useTransferHint";

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SyncPairingPath {
        Direct => "direct",
        Ir => "ir",
        Unsupported => "unsupported",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivePairing {
    pub supported: bool,
    pub path: SyncPairingPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionNote {
    pub test_id: String,
    pub title: Option<String>,
    pub class: String,
    pub text: String,
}

pub fn resolve_action_note(
    active: Option<&ActivePairing>,
    experimental: bool,
    t: &TranslateFn<'_>,
) -> Option<ActionNote> {
    let active = active?;
    let title = if experimental {
        Some(t(EXPERIMENTAL_HINT_KEY, &[]))
    } else {
        None
    };
    let class = if active.supported {
        SUPPORTED_CLASS
    } else {
        UNSUPPORTED_CLASS
    };
    let text = if active.supported && experimental {
        t(EXPERIMENTAL_PAIR_KEY, &[])
    } else if active.supported && active.path == SyncPairingPath::Direct {
        t(PATH_DIRECT_KEY, &[])
    } else if active.supported {
        t(PATH_IR_KEY, &[])
    } else {
        t(USE_TRANSFER_HINT_KEY, &[])
    };
    Some(ActionNote {
        test_id: PATH_TEST_ID.to_owned(),
        title,
        class: class.to_owned(),
        text,
    })
}
