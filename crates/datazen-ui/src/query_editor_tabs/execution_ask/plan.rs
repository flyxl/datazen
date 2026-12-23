//! Pure validation for the ordinary Run Ask chooser.
use std::{ops::Range, rc::Rc};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Current,
    Ask,
    Refuse,
}

pub(super) fn entry(ask_enabled: bool, ready: bool) -> Entry {
    match (ask_enabled, ready) {
        (false, _) => Entry::Current,
        (true, true) => Entry::Ask,
        (true, false) => Entry::Refuse,
    }
}

pub(crate) fn canonical_ranges(
    doc: &str,
    result: Option<Result<Vec<Range<usize>>, String>>,
) -> Result<Vec<Range<usize>>, String> {
    match result {
        Some(Ok(ranges)) if valid_ranges(doc, &ranges) => Ok(ranges),
        Some(Err(error)) => Err(error),
        Some(Ok(_)) | None => Err("The current SQL statements could not be verified.".into()),
    }
}

pub(super) fn supports_exact_ranges(result: Option<Result<Vec<Range<usize>>, String>>) -> bool {
    matches!(result, Some(Ok(ranges)) if ranges.is_empty())
}

/// Label only the non-whitespace portion; never change the canonical SQL range.
pub(super) fn display_lines(doc: &str, range: Range<usize>) -> Option<(u32, u32)> {
    let raw = doc.get(range.clone())?;
    let left = raw.len() - raw.trim_start().len();
    let right = raw.trim_end().len();
    if left >= right {
        return None;
    }
    let line = |offset| {
        u32::try_from(doc[..offset].bytes().filter(|&b| b == b'\n').count())
            .ok()?
            .checked_add(1)
    };
    Some((line(range.start + left)?, line(range.start + right)?))
}

fn valid_ranges(doc: &str, ranges: &[Range<usize>]) -> bool {
    let mut end = 0;
    for r in ranges {
        if r.start < end || r.start >= r.end || doc.get(r.clone()).is_none() {
            return false;
        }
        end = r.end;
    }
    true
}

/// The same caret policy as ordinary Native Run, using canonical anchors.
pub(super) fn plan(
    doc: &str,
    ranges: &[Range<usize>],
    caret: usize,
) -> Result<Option<Option<Range<usize>>>, ()> {
    if !doc.is_char_boundary(caret) || !valid_ranges(doc, ranges) {
        return Err(());
    }
    if ranges.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(
        ranges
            .iter()
            .find(|r| caret <= r.end)
            .or_else(|| {
                ranges.last().filter(|r| {
                    doc[r.end..]
                        .strip_prefix(';')
                        .is_some_and(|rest| rest.trim().is_empty())
                })
            })
            .cloned(),
    ))
}

pub(super) struct OneShot<T>(Option<(Rc<()>, T)>);

impl<T> Default for OneShot<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> OneShot<T> {
    pub(super) fn clear(&mut self) {
        self.0 = None;
    }
    pub(super) fn current(&self) -> Option<(&Rc<()>, &T)> {
        self.0.as_ref().map(|(token, p)| (token, p))
    }
    pub(super) fn arm(&mut self, value: T) {
        self.0 = Some((Rc::new(()), value));
    }
    pub(super) fn take(&mut self, want: &Rc<()>) -> Option<T> {
        if !self
            .current()
            .is_some_and(|(token, _)| Rc::ptr_eq(token, want))
        {
            return None;
        }
        self.0.take().map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_current_can_use_legacy_fallback() {
        assert_eq!(entry(false, false), Entry::Current);
        assert_eq!(entry(false, true), Entry::Current);
        assert_eq!(entry(true, false), Entry::Refuse);
        assert_eq!(entry(true, true), Entry::Ask);
        assert!(canonical_ranges("SELECT 1;", None).is_err());
        assert_eq!(
            canonical_ranges("SELECT 1;", Some(Err("denied".into()))),
            Err("denied".into())
        );
        assert!(canonical_ranges("SELECT 1;", Some(Ok(vec![0..100]))).is_err());
    }

    #[test]
    fn multi_uses_exact_second_anchor_but_known_zero_and_single_bypass() {
        let sql = "SELECT 1;\nSELECT 2;";
        let ranges = [0..8, 10..18];
        assert_eq!(plan(sql, &[], 0), Ok(None));
        assert_eq!(plan(sql, &ranges[..1], 1), Ok(None));
        assert_eq!(plan(sql, &ranges, 12), Ok(Some(Some(10..18))));
        assert_eq!(plan(sql, &ranges, sql.len()), Ok(Some(Some(10..18))));
        let trailing = "SELECT 1;\nSELECT 2; -- trailing";
        assert_eq!(plan(trailing, &ranges, trailing.len()), Ok(Some(None)));
    }

    #[test]
    fn malformed_or_non_utf8_boundary_is_not_a_bypass() {
        let sql = "SELECT '窗'; SELECT 2;";
        assert!(plan(sql, &[0..9, 14..sql.len()], 1).is_err());
        assert!(plan(sql, &[0..14, 13..sql.len()], 1).is_err());
        assert!(plan(sql, &[0..14, 15..99], 1).is_err());
    }

    #[test]
    fn ask_requires_a_positive_empty_nonexecuting_resolver_witness() {
        assert!(supports_exact_ranges(Some(Ok(vec![]))));
        assert!(!supports_exact_ranges(None));
        assert!(!supports_exact_ranges(Some(Err("unavailable".into()))));
        assert!(!supports_exact_ranges(Some(Ok(vec![0..1]))));
    }

    #[test]
    fn display_lines_ignore_trimmed_lf_and_crlf_without_moving_utf8_anchors() {
        let d = "SELECT 17;\r\n  SELECT '窗'; \r\n\r\n SELECT '多\n行'  \r\n";
        let mut spans = d.match_indices(';').map(|(i, _)| i);
        let p = spans.next().unwrap();
        let q = spans.next().unwrap();
        assert_eq!(display_lines(d, 0..p), Some((1, 1)));
        assert_eq!(display_lines(d, p + 1..q), Some((2, 2)));
        assert_eq!(display_lines(d, q + 1..d.len()), Some((4, 5)));
        assert_eq!(display_lines(d, p + 1..p + 3), None);
        let multibyte = d.find('窗').unwrap();
        assert_eq!(display_lines(d, multibyte + 1..q), None);
        let lf = "SELECT 17;\nSELECT 29;";
        assert_eq!(display_lines(lf, 10..20), Some((2, 2)));
    }

    #[test]
    fn stale_cancel_and_repeat_never_consume_a_new_current_lease() {
        let mut latch = OneShot::default();
        latch.arm(4);
        let first = Rc::clone(latch.current().unwrap().0);
        latch.clear();
        assert_eq!(latch.take(&first), None);
        latch.arm(4);
        let second = Rc::clone(latch.current().unwrap().0);
        assert_eq!(latch.take(&first), None);
        assert_eq!(latch.take(&second), Some(4));
        assert_eq!(latch.take(&second), None);
    }
}
