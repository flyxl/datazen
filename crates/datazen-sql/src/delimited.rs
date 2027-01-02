use std::iter::Peekable;
use std::str::Chars;

#[derive(Debug, Eq, PartialEq)]
pub struct ScannedCell {
    pub value: String,
    pub quoted: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ScannedRecord {
    pub cells: Vec<ScannedCell>,
    pub line: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Scanned {
    pub records: Vec<ScannedRecord>,
    pub unterminated_quote_at_line: Option<usize>,
}

#[derive(Clone, Copy)]
enum Delimiters {
    Single(char),
    Candidates,
    Newline,
}

impl Delimiters {
    fn contains(self, ch: char) -> bool {
        match self {
            Self::Single(delimiter) => ch == delimiter,
            Self::Candidates => matches!(ch, '\t' | ',' | ';'),
            Self::Newline => false,
        }
    }
}

enum Event {
    Text(char),
    QuoteStart,
    QuotedLineBreak,
    Delimiter(char),
    RowBreak,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LexError {
    Unterminated,
    Malformed,
}

struct Lexer<'a> {
    chars: Peekable<Chars<'a>>,
    delimiters: Delimiters,
    quote: char,
    strict: bool,
    started: bool,
    in_quotes: bool,
    after_quote: bool,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str, delimiters: Delimiters, quote: char, strict: bool) -> Self {
        Self {
            chars: text.chars().peekable(),
            delimiters,
            quote,
            strict,
            started: false,
            in_quotes: false,
            after_quote: false,
        }
    }

    fn consume_lf(&mut self, ch: char) {
        if ch == '\r' && self.chars.peek() == Some(&'\n') {
            self.chars.next();
        }
    }

    fn finish_field(&mut self) {
        self.started = false;
        self.after_quote = false;
    }

    fn next_event(&mut self) -> Result<Option<Event>, LexError> {
        while let Some(ch) = self.chars.next() {
            if self.in_quotes {
                if ch == self.quote {
                    if self.chars.peek() == Some(&self.quote) {
                        self.chars.next();
                        return Ok(Some(Event::Text(ch)));
                    }
                    self.in_quotes = false;
                    self.after_quote = true;
                    continue;
                }
                if matches!(ch, '\r' | '\n') {
                    self.consume_lf(ch);
                    return Ok(Some(Event::QuotedLineBreak));
                }
                return Ok(Some(Event::Text(ch)));
            }
            if ch == self.quote && !self.started {
                self.in_quotes = true;
                self.started = true;
                return Ok(Some(Event::QuoteStart));
            }
            if self.delimiters.contains(ch) {
                self.finish_field();
                return Ok(Some(Event::Delimiter(ch)));
            }
            if matches!(ch, '\n' | '\r') {
                self.consume_lf(ch);
                self.finish_field();
                return Ok(Some(Event::RowBreak));
            }
            if self.strict && self.after_quote {
                if ch.is_whitespace() {
                    continue;
                }
                return Err(LexError::Malformed);
            }
            if !self.strict || !ch.is_whitespace() {
                self.started = true;
            }
            return Ok(Some(Event::Text(ch)));
        }
        if self.in_quotes {
            Err(LexError::Unterminated)
        } else {
            Ok(None)
        }
    }
}

pub fn scan_delimited(text: &str, delimiter: char, quote_char: char) -> Scanned {
    let mut lexer = Lexer::new(text, Delimiters::Single(delimiter), quote_char, false);
    let mut records = Vec::new();
    let mut cells: Vec<ScannedCell> = Vec::new();
    let mut value = String::new();
    let mut quoted = false;
    let mut line = 1usize;
    let mut record_line = 1usize;
    let mut last_was_row_break = true;

    let end_cell = |cells: &mut Vec<ScannedCell>, value: &mut String, quoted: &mut bool| {
        cells.push(ScannedCell {
            value: std::mem::take(value),
            quoted: *quoted,
        });
        *quoted = false;
    };

    loop {
        match lexer.next_event() {
            Ok(Some(Event::QuoteStart)) => {
                quoted = true;
                last_was_row_break = false;
            }
            Ok(Some(Event::Text(ch))) => {
                value.push(ch);
                last_was_row_break = false;
            }
            Ok(Some(Event::QuotedLineBreak)) => {
                value.push('\n');
                line += 1;
            }
            Ok(Some(Event::Delimiter(_))) => {
                end_cell(&mut cells, &mut value, &mut quoted);
                last_was_row_break = false;
            }
            Ok(Some(Event::RowBreak)) => {
                end_cell(&mut cells, &mut value, &mut quoted);
                let blank =
                    cells.len() == 1 && !cells[0].quoted && cells[0].value.trim().is_empty();
                if !blank {
                    records.push(ScannedRecord {
                        cells: std::mem::take(&mut cells),
                        line: record_line,
                    });
                } else {
                    cells.clear();
                }
                line += 1;
                record_line = line;
                last_was_row_break = true;
            }
            Err(_) => {
                return Scanned {
                    records,
                    unterminated_quote_at_line: Some(record_line),
                };
            }
            Ok(None) => break,
        }
    }
    if !last_was_row_break {
        end_cell(&mut cells, &mut value, &mut quoted);
        let blank = cells.len() == 1 && !cells[0].quoted && cells[0].value.trim().is_empty();
        if !blank {
            records.push(ScannedRecord {
                cells,
                line: record_line,
            });
        }
    }
    Scanned {
        records,
        unterminated_quote_at_line: None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueListError {
    TooLarge,
    TooManyValues,
    NoValues,
    InvalidText,
    MalformedQuote,
    MixedRecords,
}

fn value_list_error(_: LexError) -> ValueListError {
    ValueListError::MalformedQuote
}

// Detection uses the same lexer as extraction; no second raw data matrix.
fn list_delimiters(text: &str) -> Result<Delimiters, ValueListError> {
    let mut lexer = Lexer::new(text, Delimiters::Candidates, '"', true);
    let mut found = [false; 3];
    while let Some(event) = lexer.next_event().map_err(value_list_error)? {
        if let Event::Delimiter(ch) = event {
            let i = match ch {
                '\t' => 0,
                ',' => 1,
                ';' => 2,
                _ => unreachable!("candidate delimiter"),
            };
            found[i] = true;
        }
    }
    Ok(found
        .iter()
        .position(|&seen| seen)
        .map_or(Delimiters::Newline, |i| {
            Delimiters::Single(['\t', ',', ';'][i])
        }))
}

fn take_value(
    values: &mut Vec<String>,
    field: &mut String,
    quoted: &mut bool,
    max_values: usize,
) -> Result<(), ValueListError> {
    let mut value = std::mem::take(field);
    if !std::mem::take(quoted) {
        let trimmed = value.trim();
        if trimmed.len() != value.len() {
            value = trimmed.to_owned();
        }
    }
    if !value.is_empty() {
        if values.len() >= max_values {
            return Err(ValueListError::TooManyValues);
        }
        values.push(value);
    }
    Ok(())
}

// A bounded flat list, not a CSV import matrix. The caller supplies its
// authoring budget. Single-delimiter lists and newline lists are supported;
// multiple nonempty records in a non-newline-delimited input are explicitly
// ambiguous and refused rather than silently joining spreadsheet cells.
pub fn scan_value_list(
    text: &str,
    max_source_bytes: usize,
    max_values: usize,
) -> Result<Vec<String>, ValueListError> {
    if text.len() > max_source_bytes {
        return Err(ValueListError::TooLarge);
    }
    if text.contains('\0') {
        return Err(ValueListError::InvalidText);
    }
    let delimiters = list_delimiters(text)?;
    let mut lexer = Lexer::new(text, delimiters, '"', true);
    let mut values = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut row_start = 0usize;
    let mut records = 0usize;
    loop {
        match lexer.next_event().map_err(value_list_error)? {
            Some(Event::QuoteStart) => {
                field.clear();
                quoted = true;
            }
            Some(Event::Text(ch)) => field.push(ch),
            Some(Event::QuotedLineBreak) => field.push('\n'),
            Some(Event::Delimiter(_)) => {
                take_value(&mut values, &mut field, &mut quoted, max_values)?;
            }
            event @ (Some(Event::RowBreak) | None) => {
                take_value(&mut values, &mut field, &mut quoted, max_values)?;
                if values.len() > row_start {
                    records += 1;
                    if records > 1 && !matches!(delimiters, Delimiters::Newline) {
                        return Err(ValueListError::MixedRecords);
                    }
                }
                row_start = values.len();
                if event.is_none() {
                    break;
                }
            }
        }
    }
    if values.is_empty() {
        Err(ValueListError::NoValues)
    } else {
        Ok(values)
    }
}

#[cfg(test)]
mod tests;
