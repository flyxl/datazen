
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
    pub(crate) const CATALOG_LANGUAGE: NativeSqlFormatLanguage = NativeSqlFormatLanguage::Sqlite;

    pub(crate) fn catalog() -> Self {
        Self::for_dialect_id(Self::CATALOG_LANGUAGE.wire())
    }

    pub fn for_dialect_id(dialect_id: &str) -> Self {
        Self {
            profile: resolve_dialect_profile(dialect_id, None),
        }
    }

    pub fn quote_identifier(&self, name: &str) -> String {
        identifier_quoting::wrap_quoted(name, self.profile.quote_style)
    }

    pub fn fold_unquoted_identifier(&self, name: &str) -> String {
        fold_identifier(name, &self.profile)
    }

    pub fn compare_identifiers(&self, a: &str, b: &str) -> bool {
        self.fold_unquoted_identifier(a) == self.fold_unquoted_identifier(b)
    }

    pub fn should_quote_identifier(&self, name: &str) -> bool {
        identifier_quoting::needs_quoting(
            name,
            self.profile.quote_style,
            self.profile.fold_case,
            self.profile.reserved_keywords.as_deref(),
        )
    }
}
