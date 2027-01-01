//! Literal byte-range traversal for already validated local JSON documents.
//! Storage callers retain their own accepted schema, duplicate-key policy,
//! file revision, locks, and raw-byte publication authority.
/// This scanner indexes ranges only in already serde-validated JSON, never
/// interpreting/narrowing an unknown field's value or rewriting its bytes.
pub(crate) struct SpanReader<'a, E> {
    invalid: fn() -> E,
    bytes: &'a [u8],
    at: usize,
}

impl<'a, E> SpanReader<'a, E> {
    pub(crate) fn new(bytes: &'a [u8], invalid: fn() -> E) -> Self {
        Self {
            bytes,
            invalid,
            at: 0,
        }
    }

    pub(crate) fn slice(&self, span: std::ops::Range<usize>) -> &'a [u8] {
        &self.bytes[span]
    }

    pub(crate) fn offset(&self) -> usize {
        self.at
    }
    pub(crate) fn peek(&mut self) -> Option<u8> {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    pub(crate) fn take(&mut self, wanted: u8) -> Result<(), E> {
        if self.peek() != Some(wanted) {
            return Err((self.invalid)());
        }
        self.at += 1;
        Ok(())
    }

    pub(crate) fn string(&mut self) -> Result<std::ops::Range<usize>, E> {
        self.peek();
        let start = self.at;
        self.take(b'"')?;
        while let Some(byte) = self.bytes.get(self.at).copied() {
            self.at += 1;
            if byte == b'"' {
                return Ok(start..self.at);
            }
            if byte == 92 {
                self.bytes.get(self.at).ok_or_else(self.invalid)?;
                self.at += 1;
            }
        }
        Err((self.invalid)())
    }

    pub(crate) fn value(&mut self) -> Result<std::ops::Range<usize>, E> {
        let first = self.peek().ok_or_else(self.invalid)?;
        let start = self.at;
        if first == b'"' {
            return self.string();
        }
        if matches!(first, b'[' | b'{') {
            let mut nesting = 0usize;
            while let Some(byte) = self.bytes.get(self.at).copied() {
                match byte {
                    b'"' => {
                        self.string()?;
                        continue;
                    }
                    b'[' | b'{' => nesting += 1,
                    b']' | b'}' => {
                        nesting = nesting.checked_sub(1).ok_or_else(self.invalid)?;
                        if nesting == 0 {
                            self.at += 1;
                            return Ok(start..self.at);
                        }
                    }
                    _ => {}
                }
                self.at += 1;
            }
            return Err((self.invalid)());
        }
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(*b, b',' | b']' | b'}'))
        {
            self.at += 1;
        }
        if start == self.at {
            return Err((self.invalid)());
        }
        Ok(start..self.at)
    }
}

#[cfg(test)]
mod tests;
