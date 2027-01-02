#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ConnectionDraft {
    pub name: String,
    pub engine: String,
    pub address: String,
    pub username: String,
    pub password: String,
    pub database: String,
}

pub enum ConnectionMutationStart<T> {
    Complete(Result<T, String>),
    Pending,
}

impl ConnectionDraft {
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
