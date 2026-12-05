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
