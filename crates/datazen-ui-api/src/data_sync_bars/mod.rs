mod endpoints;

#[cfg(test)]
mod tests;

pub use endpoints::{
    resolve_action_note, ActionNote, ActivePairing, SyncPairingPath, EXPERIMENTAL_HINT_KEY,
    EXPERIMENTAL_PAIR_KEY, PATH_DIRECT_KEY, PATH_IR_KEY, PATH_TEST_ID, SUPPORTED_CLASS,
    UNSUPPORTED_CLASS, USE_TRANSFER_HINT_KEY,
};

pub type TranslateFn<'a> = dyn Fn(&str, &[(&str, String)]) -> String + 'a;
