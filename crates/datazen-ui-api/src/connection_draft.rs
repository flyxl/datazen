/// The connection form's one save (E5): the fields both ports speak — the
/// memory port keeps its name/engine/address semantics and ignores the
/// credentials, the live host maps all six onto its `ConnectionConfig`
/// (the password lands sealed, never in the file's plaintext).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ConnectionDraft {
    pub name: String,
    pub engine: String,
    /// "host" or "host:port".
    pub address: String,
    pub username: String,
    pub password: String,
    pub database: String,
}

/// The shared form accepts either an immediate host result or a job receipt.
pub enum ConnectionMutationStart<T> {
    Complete(Result<T, String>),
    Pending,
}

impl ConnectionDraft {
    /// Interpret the network endpoint identically for desktop and browser hosts.
    pub fn network_endpoint(&self) -> Result<(&str, Option<u16>), &'static str> {
        let address = self.address.trim();
        if address.is_empty() {
            return Err("address is required");
        }
        match address.rsplit_once(':') {
            Some((host, port)) => Ok((
                host,
                Some(
                    port.parse::<u16>()
                        .map_err(|_| "the address must be host or host:port with a numeric port")?,
                ),
            )),
            None => Ok((address, None)),
        }
    }

    pub fn display_name(&self) -> &str {
        match self.name.trim() {
            "" => "Untitled",
            name => name,
        }
    }

    /// Preserve the ASCII id format used in saved profiles. When no ASCII
    /// words remain, each store supplies its own historical fallback.
    pub fn available_id<'a>(
        &self,
        existing: impl IntoIterator<Item = &'a str>,
        fallback: impl FnOnce() -> String,
    ) -> String {
        let mut base = self
            .display_name()
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        base.make_ascii_lowercase();
        if base.is_empty() {
            base = fallback();
        }
        let taken: std::collections::HashSet<_> = existing.into_iter().collect();
        let mut candidate = base.clone();
        let mut suffix = 2;
        while taken.contains(candidate.as_str()) {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        candidate
    }
}

#[cfg(test)]
mod tests;
