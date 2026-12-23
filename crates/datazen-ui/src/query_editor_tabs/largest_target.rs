// SPDX-License-Identifier: GPL-3.0-or-later
//! Staged pure interpretation and identity proof. No UI or execution consumers.
//! The React boundary scanner, ranges and target resolver are derived from
//! DataZen 5fc019e2962b4750e5dd62fa1b7162ca0e50a8df, under GPL-3.0-or-later:
//! packages/extension-points/src/sql-editor/{scanner,tokens,statementRanges,lineIndex,kindHint}.ts
//! and packages/frontend/src/windows/connection/query/resolveExecutionTarget.ts.
//! No CodeMirror state or JavaScript runtime. Offsets from React are UTF-16;
//! only an independent SQLite complete-document framing can attest UTF-8 bytes.
include!("largest_target/scanner.rs");
include!("largest_target/ranges.rs");
include!("largest_target/caret.rs");
include!("largest_target/identity.rs");

#[cfg(test)]
#[path = "largest_target/tests.rs"]
mod tests;

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PlanRefusal {
    Input,
    Unsupported,
    Degraded,
    InvalidCaret,
    NoStatement,
    Authority,
}

// Not an execution token. Keep all fields private to the helper.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ModelTarget(Identity);

#[cfg(test)]
impl ModelTarget {
    pub(super) fn bytes<'a>(&self, document: &'a str) -> Option<&'a str> {
        document.get(self.0.payload.clone())
    }
}

#[cfg(test)]
pub(super) fn plan_for_review_model(
    document: &str,
    caret_byte: usize,
    authoritative: impl Fn(&str) -> Result<Vec<std::ops::Range<usize>>, ()>,
) -> Result<ModelTarget, PlanRefusal> {
    // Small fixed bound before nested scanning, reparsing or allocation.
    if document.len() > 4096 || document.as_bytes().contains(&0) {
        return Err(PlanRefusal::Input);
    }
    let prefix = document
        .get(..caret_byte)
        .ok_or(PlanRefusal::InvalidCaret)?;
    let caret = prefix.encode_utf16().count();
    let text: Vec<_> = document.encode_utf16().collect();
    let spans = base_ranges(&text).map_err(|_| PlanRefusal::Unsupported)?;
    let (tokens, _) = scan_boundary(&text);
    let decision =
        resolve(&text, caret, &[], Strategy::Largest, &spans, &tokens).map_err(|e| match e {
            Refusal::UnsupportedMetadata => PlanRefusal::Unsupported,
            Refusal::DegradedRanges => PlanRefusal::Degraded,
            Refusal::InvalidCaret => PlanRefusal::InvalidCaret,
        })?;
    let span = decision
        .chosen
        .and_then(|index| spans.get(index))
        .ok_or(PlanRefusal::NoStatement)?;
    verified_identity(document, &text, span, authoritative)
        .map(ModelTarget)
        .map_err(|_| PlanRefusal::Authority)
}
