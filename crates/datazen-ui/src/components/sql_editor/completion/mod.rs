//! Identifier rules shared by the live SQL editor and its completions.

use crate::support::sql_dialects::dialect_profile::{
    fold_identifier, resolve_dialect_profile, SqlDialectProfile,
};
use crate::support::sql_dialects::identifier_quoting;
use datazen_ui_api::native_sql_format::NativeSqlFormatLanguage;

#[derive(Clone, Debug)]
pub struct SqlCompletionDialect {
    profile: SqlDialectProfile,
}

impl SqlCompletionDialect {
    /// The catalog grammar verified by the native worksheet.
    pub(crate) const CATALOG_LANGUAGE: NativeSqlFormatLanguage = NativeSqlFormatLanguage::Sqlite;

    pub(crate) fn catalog() -> Self {
        Self::for_dialect_id(Self::CATALOG_LANGUAGE.wire())
    }

    /// `getDialectAdapter(dialectId)` — unknown ids resolve to `standard`,
    /// the React fallback.
    pub fn for_dialect_id(dialect_id: &str) -> Self {
        Self {
            profile: resolve_dialect_profile(dialect_id, None),
        }
    }

    /// `adapter.quoteIdentifier(name)` — wrap in the dialect's quote style,
    /// escaping the closer.
    pub fn quote_identifier(&self, name: &str) -> String {
        identifier_quoting::wrap_quoted(name, self.profile.quote_style)
    }

    /// `adapter.foldUnquotedIdentifier(name)` — fold the way the dialect's
    /// parser folds unquoted identifiers.
    pub fn fold_unquoted_identifier(&self, name: &str) -> String {
        fold_identifier(name, &self.profile)
    }

    /// `adapter.compareIdentifiers(a, b)` — equality after folding both
    /// sides.
    pub fn compare_identifiers(&self, a: &str, b: &str) -> bool {
        self.fold_unquoted_identifier(a) == self.fold_unquoted_identifier(b)
    }

    /// `adapter.shouldQuoteIdentifier(name)` — `needsQuoting` from
    /// `lib/sqlDialects/identifierQuoting.ts` (absorbed into the shared
    /// `identifier_quoting` module by T083): empty and non-plain names
    /// quote, reserved words quote (the dialect's extras included), and a
    /// fold case that would change the spelling quotes.
    pub fn should_quote_identifier(&self, name: &str) -> bool {
        identifier_quoting::needs_quoting(
            name,
            self.profile.quote_style,
            self.profile.fold_case,
            self.profile.reserved_keywords.as_deref(),
        )
    }
}
