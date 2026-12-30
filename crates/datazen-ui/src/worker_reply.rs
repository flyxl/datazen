//! One-shot results from native workers. Only an empty, connected channel
//! needs a wake-up. A delivered answer or a stopped worker retires the slot.
use rune::Tx;
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

pub(crate) fn take<T, E>(
    slot: &mut Option<Receiver<Result<T, E>>>,
    tx: &mut Tx,
    delay: Duration,
    disconnected: impl Into<E>,
) -> Option<Result<T, E>> {
    let reply = match slot.as_ref()?.try_recv() {
        Ok(reply) => reply,
        Err(TryRecvError::Empty) => {
            tx.wake_after(delay);
            return None;
        }
        Err(TryRecvError::Disconnected) => Err(disconnected.into()),
    };
    *slot = None;
    Some(reply)
}

pub(crate) fn database<T>(
    slot: &mut Option<Receiver<Result<T, String>>>,
    tx: &mut Tx,
) -> Option<Result<T, String>> {
    take(
        slot,
        tx,
        Duration::from_millis(30),
        "The database operation worker stopped.",
    )
}

pub(crate) fn structure<T>(
    slot: &mut Option<Receiver<Result<T, String>>>,
    tx: &mut Tx,
) -> Option<Result<T, String>> {
    take(
        slot,
        tx,
        Duration::from_millis(25),
        "The structure worker stopped.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn empty_is_pending_but_success_error_and_disconnect_are_terminal() {
        let mut tx = Tx::default();
        for answer in [Some(Ok(7)), Some(Err("from worker".to_string())), None] {
            let (sender, receiver) = channel();
            let mut slot = Some(receiver);
            assert_eq!(structure(&mut slot, &mut tx), None);
            assert!(slot.is_some());
            if let Some(result) = &answer {
                sender.send(result.clone()).unwrap();
            }
            drop(sender);
            let expected = answer.unwrap_or_else(|| Err("The structure worker stopped.".into()));
            assert_eq!(structure(&mut slot, &mut tx), Some(expected));
            assert!(slot.is_none());
            assert_eq!(structure(&mut slot, &mut tx), None);
        }
    }
}
