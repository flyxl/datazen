

use crate::ui::prelude::*;

use crate::ui::palette::{ai_amber_border, ai_amber_fill, ai_amber_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextItem {
    pub kind: ContextKind,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    File,
    Dir,
    Table,
}

pub struct AiEgressNotice<'a> {
    context_items: &'a [ContextItem],
    egress_summary: Option<&'a str>,
    database: Option<&'a str>,
    strict_egress: bool,
}

impl<'a> AiEgressNotice<'a> {
    pub fn new(
        context_items: &'a [ContextItem],
        egress_summary: Option<&'a str>,
        database: Option<&'a str>,
    ) -> Self {
        Self {
            context_items,
            egress_summary,
            database,
            strict_egress: true,
        }
    }

    crate::ui::setters! {
        pub strict_egress: bool;
    }

    pub fn context_files(&self) -> Vec<&'a ContextItem> {
        self.context_items
            .iter()
            .filter(|item| matches!(item.kind, ContextKind::File | ContextKind::Dir))
            .collect()
    }

    fn summary_text(&self) -> Option<&'a str> {
        self.egress_summary.map(str::trim).filter(|s| !s.is_empty())
    }

    fn database_label(&self) -> Option<String> {
        let database = self.database.map(str::trim)?;
        if database.is_empty() {
            return None;
        }
        Some(t("chat.egressDatabase").replacen("{database}", database, 1))
    }

    fn messages(&self) -> Vec<&'static str> {
        let mut messages = Vec::new();
        if !self.strict_egress {
            messages.push(t("chat.egressNoticeRelaxed"));
        }
        if !self.context_files().is_empty() {
            messages.push(t("chat.egressNoticeContext"));
        }
        messages
    }

    pub fn build(self, dark: bool) -> Option<El> {
        let summary = self.summary_text();
        let database = self.database_label();
        let messages = self.messages();
        if self.strict_egress && messages.is_empty() && summary.is_none() {
            return None;
        }
        let k = kit(dark);
        let mut notice = crate::ui::layout::flexible_stack("ai-egress-notice", 2.0)
            .px(8.0)
            .py(6.0)
            .radius(k.radius.sm)
            .border(1.0, ai_amber_border(dark))
            .fill(ai_amber_fill(dark));
        notice.push_some(summary, |summary| {
            styled_text(summary, k.ty.text_xsmall_medium, ai_amber_text(dark))
                .key("ai-egress-summary")
                .wrap()
        });
        notice.push_some(database, |database| {
            styled_text(
                database,
                k.ty.text_xsmall,
                k.alpha(ai_amber_text(dark), 0.70),
            )
            .key("ai-egress-database")
            .wrap()
        });
        for (index, message) in messages.into_iter().enumerate() {
            notice = notice.child(
                styled_text(message, k.ty.text_xsmall, ai_amber_text(dark))
                    .key(format!("ai-egress-message-{index}"))
                    .wrap(),
            );
        }
        Some(notice)
    }
}
