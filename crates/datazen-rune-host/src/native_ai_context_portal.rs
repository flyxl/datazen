//! Descriptor-only OpenURI transport. Only a verified, owned local context
//! directory should be passed here. Not advertised until the host wires ownership.
use futures_util::StreamExt;
use std::{collections::HashMap, fs::File, time::Duration};
use tokio::sync::oneshot;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const RPC: Duration = Duration::from_secs(8);

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Accepted,
    Cancelled,
    Unavailable,
    Failed,
}

fn response(status: u32) -> Outcome {
    match status {
        0 => Outcome::Accepted,
        1 => Outcome::Cancelled,
        _ => Outcome::Failed,
    }
}

/// Run from a Tokio worker. Sending or dropping the cancellation sender
/// retires this request. Portal acceptance does not attest to a rendered window.
pub(crate) async fn open(
    directory: File,
    parent: &str,
    mut cancel: oneshot::Receiver<()>,
) -> Outcome {
    if !directory.metadata().is_ok_and(|metadata| metadata.is_dir()) {
        return Outcome::Failed;
    }
    let prepare = async {
        let conn = Connection::session().await.ok()?;
        let portal = Proxy::new(&conn, DEST, PATH, "org.freedesktop.portal.OpenURI")
            .await
            .ok()?;
        if portal.get_property::<u32>("version").await.ok()? < 2 {
            return None;
        }
        let sender = conn
            .unique_name()?
            .trim_start_matches(':')
            .replace('.', "_");
        let token = format!("datazen_{}", uuid::Uuid::new_v4().simple());
        let path = format!("{PATH}/request/{sender}/{token}");
        let request = Proxy::new(&conn, DEST, path.clone(), "org.freedesktop.portal.Request")
            .await
            .ok()?;
        let signals = request.receive_signal("Response").await.ok()?;
        Some((portal, request, signals, token, path))
    };
    let (portal, request, mut signals, token, path) = tokio::select! {
        biased;
        _ = &mut cancel => return Outcome::Cancelled,
        result = tokio::time::timeout(RPC, prepare) => match result {
            Ok(Some(parts)) => parts,
            _ => return Outcome::Unavailable,
        }
    };

    // OpenDirectory would reveal the supplied item in its parent, not open it.
    let options = HashMap::from([("handle_token", Variant::from(token.as_str()))]);
    let fd = zbus::zvariant::Fd::from(&directory);
    let body = (parent, fd, options);
    let submit = async {
        let result: zbus::Result<OwnedObjectPath> = portal.call("OpenFile", &body).await;
        result
    };
    let result = tokio::select! {
        biased;
        _ = &mut cancel => Outcome::Cancelled,
        sent = tokio::time::timeout(RPC, submit) => match sent {
            Ok(Ok(handle)) if handle.as_str() == path => tokio::select! {
                biased;
                _ = &mut cancel => Outcome::Cancelled,
                result = tokio::time::timeout(Duration::from_secs(120), signals.next()) => match result {
                    Ok(Some(message)) => message.body()
                        .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
                        .map_or(Outcome::Failed, |(status, _)| response(status)),
                    _ => Outcome::Failed,
                }
            },
            // Do not accept a different path; this caller never subscribed to it.
            _ => Outcome::Failed,
        }
    };
    if result != Outcome::Accepted {
        let _ = tokio::time::timeout(RPC, request.call::<_, _, ()>("Close", &())).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_success_is_accepted() {
        assert_eq!(response(0), Outcome::Accepted);
        assert_eq!(response(1), Outcome::Cancelled);
        for status in [2, 3, u32::MAX] {
            assert_eq!(response(status), Outcome::Failed);
        }
    }
}
