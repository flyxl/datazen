
use std::rc::Rc;

pub const COPIED_FEEDBACK_MS: u64 = 1500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SqlDialect {
    #[default]
    PostgreSql,
    MySql,
    Sqlite,
    MariaDb,
    SqlServer,
    Oracle,
    ClickHouse,
}

impl SqlDialect {
    crate::ui::choice_labels! {
        pub fn value;
        pub fn label;
        {
            PostgreSql => ("postgresql", "PostgreSQL"),
            MySql => ("mysql", "MySQL"),
            Sqlite => ("sqlite", "SQLite"),
            MariaDb => ("mariadb", "MariaDB"),
            SqlServer => ("sqlserver", "SQL Server"),
            Oracle => ("oracle", "Oracle"),
            ClickHouse => ("clickhouse", "ClickHouse"),
        }
        pub const ALL: [SqlDialect; 7];
    }

    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|dialect| dialect.value() == value)
    }
}

const SQL_KEYWORDS: [&str; 21] = [
    "SELECT", "INSERT", "UPDATE", "DELETE", "WITH", "CREATE", "ALTER", "DROP", "EXPLAIN", "SHOW",
    "DESCRIBE", "PRAGMA", "TRUNCATE", "GRANT", "REVOKE", "BEGIN", "COMMIT", "ROLLBACK", "SET",
    "USE", "VACUUM",
];

pub fn is_sql_code_block(language: &str, code: &str) -> bool {
    const SQL_LANGUAGES: [&str; 6] = [
        "sql",
        "mysql",
        "postgresql",
        "postgres",
        "sqlite",
        "mariadb",
    ];
    if SQL_LANGUAGES.contains(&language.to_ascii_lowercase().as_str()) {
        return true;
    }
    looks_like_sql(code)
}

pub fn looks_like_sql(code: &str) -> bool {
    let first_line = code.lines().next().unwrap_or("");
    let trimmed = first_line.trim_start();
    let run_end = trimmed
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(trimmed.len());
    let word = &trimmed[..run_end];
    if word.is_empty() {
        return false;
    }
    if trimmed[run_end..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return false;
    }
    SQL_KEYWORDS.contains(&word.to_ascii_uppercase().as_str())
}

pub fn code_block_label<'a>(language: &'a str, is_sql: bool) -> &'a str {
    if !language.is_empty() {
        language
    } else if is_sql {
        "sql"
    } else {
        "code"
    }
}

pub fn display_label(language: &str, is_sql: bool) -> String {
    code_block_label(language, is_sql).to_uppercase()
}

pub fn run_language<'a>(language: &'a str) -> &'a str {
    if language.is_empty() {
        "sql"
    } else {
        language
    }
}

#[derive(Clone, Debug)]
pub struct AiCodeBlockState {
    pub fullscreen: bool,
    pub selected_dialect: SqlDialect,
    pub dialect_open: bool,
    pub copied: bool,
    pub copy_request: u64,
}

impl Default for AiCodeBlockState {
    fn default() -> Self {
        Self {
            fullscreen: false,
            selected_dialect: SqlDialect::default(),
            dialect_open: false,
            copied: false,
            copy_request: 0,
        }
    }
}

impl AiCodeBlockState {
    pub fn new(sql_dialect: &str) -> Self {
        Self {
            selected_dialect: SqlDialect::from_value(sql_dialect).unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        self.dialect_open = false;
    }

    pub fn set_dialect(&mut self, dialect: SqlDialect) {
        self.selected_dialect = dialect;
        self.dialect_open = false;
    }

    pub fn toggle_dialect_open(&mut self) {
        self.dialect_open = !self.dialect_open;
    }

    pub fn close_dialect(&mut self) {
        self.dialect_open = false;
    }

    pub fn copy_pressed(&mut self) -> u64 {
        self.copy_request += 1;
        self.copied = true;
        self.copy_request
    }

    pub fn expire_copy_feedback(&mut self, request: u64) -> bool {
        if request == self.copy_request {
            self.copied = false;
            true
        } else {
            false
        }
    }

    pub fn fail_copy(&mut self, request: u64) -> bool {
        if request == self.copy_request {
            self.copied = false;
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug)]
pub struct AiCodeBlockProps {
    pub language: String,
    pub code: String,
    pub sql_dialect: SqlDialect,
    pub show_actions: bool,
    pub is_streaming: bool,
}

impl Default for AiCodeBlockProps {
    fn default() -> Self {
        Self::new("", "")
    }
}

impl AiCodeBlockProps {
    pub fn new(language: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            language: language.into(),
            code: code.into(),
            sql_dialect: SqlDialect::default(),
            show_actions: true,
            is_streaming: false,
        }
    }

    crate::ui::setters! {
        pub sql_dialect: SqlDialect;
        pub show_actions: bool;
        pub is_streaming: bool;
    }
}

pub fn apply_dialect_choice<S>(
    set_dialect: SetDialectFn<S>,
    close_dialect: CloseDialectFn<S>,
    s: &mut S,
    value: &str,
) {
    if let Some(dialect) = SqlDialect::from_value(value) {
        set_dialect(s, dialect);
    }
    close_dialect(s);
}

pub type ReadCodeBlockStateFn<S> = Rc<dyn Fn(&S) -> AiCodeBlockState>;

pub type ToggleFullscreenFn<S> = Rc<dyn Fn(&mut S)>;

pub type SetDialectFn<S> = Rc<dyn Fn(&mut S, SqlDialect)>;

pub type ToggleDialectOpenFn<S> = Rc<dyn Fn(&mut S)>;

pub type CloseDialectFn<S> = Rc<dyn Fn(&mut S)>;

pub type CopyPressedFn<S> = Rc<dyn Fn(&mut S) -> u64>;
