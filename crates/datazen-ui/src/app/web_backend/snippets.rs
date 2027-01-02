use super::*;
use crate::app::web_snippets::{decode, prepare};
use datazen_ui_api::native_legacy_snippets::{Delivery, Error, Owner, Request};

#[derive(Default)]
pub(super) enum Flight {
    #[default]
    Idle,
    Pending(Owner),
    Ready(Delivery),
}

fn error(value: JsValue) -> Error {
    let code = Reflect::get(&value, &"code".into())
        .ok()
        .and_then(|value| value.as_string());
    match code.as_deref() {
        Some("ContextConflict") => Error::Stale,
        Some("InvalidArgument") => Error::Invalid,
        Some("PayloadTooLarge") => Error::TooLarge,
        _ => Error::Unavailable,
    }
}

fn new_id() -> Result<String, Error> {
    let crypto =
        Reflect::get(&js_sys::global(), &"crypto".into()).map_err(|_| Error::Unavailable)?;
    let random_uuid = Reflect::get(&crypto, &"randomUUID".into())
        .ok()
        .and_then(|function| function.dyn_into::<Function>().ok())
        .ok_or(Error::Unavailable)?;
    random_uuid
        .call0(&crypto)
        .ok()
        .and_then(|value| value.as_string())
        .filter(|id| !id.is_empty())
        .ok_or(Error::Unavailable)
}

impl datazen_ui_api::ports::SqlWorkspacePort for WebAdapter {
    fn supports_native_legacy_snippets(&self) -> bool {
        true
    }

    fn remote_snippets_login_current(&self) -> Option<bool> {
        Some(self.settings_identity.current())
    }

    fn begin_native_legacy_snippets(
        &mut self,
        owner: Owner,
        request: Request,
    ) -> Result<(), Error> {
        if !self.settings_identity.current() {
            return Err(Error::Unavailable);
        }
        if !matches!(*self.mailbox.snippets.borrow(), Flight::Idle) {
            return Err(Error::Busy);
        }
        let identity = self.settings_identity.clone();
        let (body, witness) = prepare(
            request,
            &identity.organization_id,
            &identity.principal_id,
            new_id,
        )?;
        let (operation, argument) = match body {
            Some(body) => ("mutateSqlSnippets", body.into()),
            None => ("readSqlSnippets", JsValue::UNDEFINED),
        };
        self.mailbox.snippets.replace(Flight::Pending(owner));
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let response = call_raw(&dispatch, operation, &argument).await;
            let result = if identity.current() {
                response.map_err(error).and_then(|reply| {
                    let bytes = read_reply_bytes(reply).map_err(|_| Error::Unavailable)?;
                    decode(
                        &bytes,
                        &identity.organization_id,
                        &identity.principal_id,
                        witness,
                    )
                })
            } else {
                Err(Error::Unavailable)
            };
            {
                let mut flight = mailbox.snippets.borrow_mut();
                if !matches!(*flight, Flight::Pending(pending) if pending == owner) {
                    return;
                }
                *flight = Flight::Ready(Delivery { owner, result });
            }
            mailbox.wake();
        });
        Ok(())
    }

    fn poll_native_legacy_snippets(&mut self) -> Option<Delivery> {
        let mut flight = self.mailbox.snippets.borrow_mut();
        if !matches!(*flight, Flight::Ready(_)) {
            return None;
        }
        let Flight::Ready(mut ready) = std::mem::take(&mut *flight) else {
            return None;
        };
        if !self.settings_identity.current() {
            ready.result = Err(Error::Unavailable);
        }
        Some(ready)
    }
}
