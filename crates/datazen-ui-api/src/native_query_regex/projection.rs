//! Lossless boundary translation between a Native draft and the LF-only
//! regular-expression worker view. No edits are applied in this module.

use std::{borrow::Cow, ops::Range};

use super::{Edit, Error, Operation, Outcome, MAX_DOC};

struct Break {
    source: usize,
    normalized: usize,
}

/// Offsets in both coordinate spaces are UTF-8 scalar boundaries. The byte
/// edge inside a source CRLF is deliberately unrepresentable in the worker.
pub struct Projection<'a> {
    original: &'a str,
    normalized: Cow<'a, str>,
    breaks: Vec<Break>,
}

impl<'a> Projection<'a> {
    /// Accept mixed LF/CRLF but not bare CR. Check the source byte budget
    /// before scanning or allocating, even when CRLF would normalize smaller.
    pub fn new(original: &'a str) -> Result<Self, Error> {
        if original.len() > MAX_DOC {
            return Err(Error::Limit);
        }
        if !original.contains('\r') {
            return Ok(Self {
                original,
                normalized: Cow::Borrowed(original),
                breaks: Vec::new(),
            });
        }

        let mut normalized = String::with_capacity(original.len() - 1);
        let mut breaks = Vec::new();
        let mut from = 0;
        for (at, _) in original.match_indices('\r') {
            if original.as_bytes().get(at + 1) != Some(&b'\n') {
                return Err(Error::UnsupportedRange);
            }
            normalized.push_str(&original[from..at]);
            breaks.push(Break {
                source: at,
                normalized: normalized.len(),
            });
            // Skip only CR. The retained LF and all other original bytes
            // are copied by the next chunk or by the trailing append.
            from = at + 1;
        }
        normalized.push_str(&original[from..]);
        Ok(Self {
            original,
            normalized: Cow::Owned(normalized),
            breaks,
        })
    }

    pub fn normalized(&self) -> &str {
        &self.normalized
    }

    pub fn to_normalized(&self, original: Range<usize>) -> Result<Range<usize>, Error> {
        if self.original.get(original.clone()).is_none() {
            return Err(Error::UnsupportedRange);
        }
        Ok(self.normalize_edge(original.start)?..self.normalize_edge(original.end)?)
    }

    pub fn to_original(&self, normalized: Range<usize>) -> Result<Range<usize>, Error> {
        if self.normalized.get(normalized.clone()).is_none() {
            return Err(Error::UnsupportedRange);
        }
        Ok(self.source_edge(normalized.start)..self.source_edge(normalized.end))
    }

    fn normalize_edge(&self, original: usize) -> Result<usize, Error> {
        let preceding = self.breaks.partition_point(|edge| edge.source < original);
        if preceding != 0 && self.breaks[preceding - 1].source + 1 == original {
            return Err(Error::UnsupportedRange);
        }
        Ok(original - preceding)
    }

    fn source_edge(&self, normalized: usize) -> usize {
        normalized
            + self
                .breaks
                .partition_point(|edge| edge.normalized < normalized)
    }

    /// Translate a checked worker result without applying it. No result is
    /// returned for a different original byte snapshot, including one with
    /// identical normalized text but changed line endings. The editor must
    /// still check tab, document revision (including identical-byte ABA),
    /// all current selection state and command ownership, then apply edits
    /// against the exact original source in one transaction.
    ///
    /// Replacement inserts remain LF as returned by the worker. An unchanged
    /// source span never acquires newly normalized line endings.
    pub fn checked_outcome(
        &self,
        current_original: &str,
        operation: Operation,
        original_main: Range<usize>,
        outcome: Outcome,
    ) -> Result<Option<Outcome>, Error> {
        if self.original != current_original {
            return Ok(None);
        }
        let normalized_main = self.to_normalized(original_main.clone())?;
        outcome.check(operation, self.normalized(), normalized_main)?;

        let lift = |r| self.to_original(r).map_err(|_| Error::InvalidReply);
        let mapped = match outcome {
            Outcome::Select(hits) => {
                Outcome::Select(hits.into_iter().map(lift).collect::<Result<_, _>>()?)
            }
            Outcome::Edits { edits, following } => {
                let edits = edits
                    .into_iter()
                    .map(|Edit { range, insert }| {
                        Ok(Edit {
                            range: lift(range)?,
                            insert,
                        })
                    })
                    .collect::<Result<_, Error>>()?;
                Outcome::Edits {
                    edits,
                    following: following.map(lift).transpose()?,
                }
            }
        };
        // A normal-sized LF result could exceed the original output limit
        // once untouched CRLF bytes are counted. Re-check after projection.
        mapped.check(operation, current_original, original_main)?;
        Ok(Some(mapped))
    }
}

#[cfg(test)]
mod tests;
