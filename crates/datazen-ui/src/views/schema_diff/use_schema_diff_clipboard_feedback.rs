
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaDiffFeedbackKind {
    Summary,
    Sql,
    Config,
}

pub const SCHEMA_DIFF_FEEDBACK_MS: i64 = 2_000;

#[derive(Default)]
pub struct SchemaDiffClipboardFeedback {
    feedback: Option<SchemaDiffFeedbackKind>,
    clear_at_ms: Option<i64>,
}

impl SchemaDiffClipboardFeedback {
    pub fn show(&mut self, kind: SchemaDiffFeedbackKind, now_ms: i64) {
        self.feedback = Some(kind);
        self.clear_at_ms = Some(now_ms + SCHEMA_DIFF_FEEDBACK_MS);
    }

    pub fn tick(&mut self, now_ms: i64) {
        if self.clear_at_ms.is_some_and(|clear_at| now_ms >= clear_at) {
            self.feedback = None;
            self.clear_at_ms = None;
        }
    }

    pub fn feedback(&self) -> Option<SchemaDiffFeedbackKind> {
        self.feedback
    }

    pub fn clear_at_ms(&self) -> Option<i64> {
        self.clear_at_ms
    }
}

#[doc(hidden)]
pub mod tests {
    use super::*;

    #[test]
    fn shows_a_kind_and_clears_after_the_window() {
        let mut feedback = SchemaDiffClipboardFeedback::default();
        assert_eq!(feedback.feedback(), None);
        assert_eq!(feedback.clear_at_ms(), None);

        feedback.show(SchemaDiffFeedbackKind::Summary, 1_000);
        assert_eq!(feedback.feedback(), Some(SchemaDiffFeedbackKind::Summary));
        assert_eq!(
            feedback.clear_at_ms(),
            Some(1_000 + SCHEMA_DIFF_FEEDBACK_MS)
        );
        feedback.tick(2_999);
        assert_eq!(feedback.feedback(), Some(SchemaDiffFeedbackKind::Summary));
        feedback.tick(3_000);
        assert_eq!(feedback.feedback(), None);
        assert_eq!(feedback.clear_at_ms(), None);
        feedback.tick(10_000);
        assert_eq!(feedback.feedback(), None);
    }

    #[test]
    fn a_new_show_replaces_the_window() {
        let mut feedback = SchemaDiffClipboardFeedback::default();
        feedback.show(SchemaDiffFeedbackKind::Sql, 0);
        feedback.show(SchemaDiffFeedbackKind::Config, 5_000);
        assert_eq!(feedback.feedback(), Some(SchemaDiffFeedbackKind::Config));
        assert_eq!(
            feedback.clear_at_ms(),
            Some(5_000 + SCHEMA_DIFF_FEEDBACK_MS)
        );
        feedback.tick(2_000);
        assert_eq!(feedback.feedback(), Some(SchemaDiffFeedbackKind::Config));
    }
}
