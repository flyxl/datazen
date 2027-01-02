use super::{ValuePresentationNamePattern, MAX_PATTERN_LENGTH};

const MAX_REPETITION_COUNT: u64 = 100;


#[derive(Clone, Copy, Debug)]
struct PatternNodeFlags {
    has_quantifier: bool,
    has_alternation: bool,
    nullable: bool,
}

const EMPTY_FLAGS: PatternNodeFlags = PatternNodeFlags {
    has_quantifier: false,
    has_alternation: false,
    nullable: true,
};

fn merge_sequence_flags(terms: &[PatternNodeFlags]) -> PatternNodeFlags {
    PatternNodeFlags {
        has_quantifier: terms.iter().any(|t| t.has_quantifier),
        has_alternation: terms.iter().any(|t| t.has_alternation),
        nullable: terms.iter().all(|t| t.nullable),
    }
}

struct RestrictedPatternParser<'a> {
    source: &'a [u8],
    pos: usize,
}

impl<'a> RestrictedPatternParser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source: source.as_bytes(),
            pos: 0,
        }
    }

    fn parse(&mut self) -> Result<PatternNodeFlags, String> {
        let flags = self.parse_alternation(false)?;
        if self.pos != self.source.len() {
            return Err(format!(
                "unexpected character {:?} at offset {}",
                self.source.get(self.pos).map(|b| *b as char),
                self.pos
            ));
        }
        Ok(flags)
    }

    fn parse_alternation(&mut self, in_group: bool) -> Result<PatternNodeFlags, String> {
        let mut branches = vec![self.parse_sequence(in_group)?];
        while self.peek() == Some(b'|') {
            self.pos += 1;
            branches.push(self.parse_sequence(in_group)?);
        }
        if in_group && self.peek() != Some(b')') {
            return Err("unclosed group".to_string());
        }
        Ok(PatternNodeFlags {
            has_quantifier: branches.iter().any(|b| b.has_quantifier),
            has_alternation: branches.len() > 1 || branches.iter().any(|b| b.has_alternation),
            nullable: branches.iter().any(|b| b.nullable),
        })
    }

    fn parse_sequence(&mut self, in_group: bool) -> Result<PatternNodeFlags, String> {
        let mut terms: Vec<PatternNodeFlags> = Vec::new();
        loop {
            match self.peek() {
                None => break,
                Some(b'|') => break,
                Some(b')') if in_group => break,
                Some(b')') => return Err("unmatched closing parenthesis".to_string()),
                _ => terms.push(self.parse_term()?),
            }
        }
        if terms.is_empty() {
            Ok(EMPTY_FLAGS)
        } else {
            Ok(merge_sequence_flags(&terms))
        }
    }

    fn parse_term(&mut self) -> Result<PatternNodeFlags, String> {
        let atom = self.parse_atom()?;
        let Some(min) = self.parse_quantifier()? else {
            return Ok(atom);
        };
        if atom.has_quantifier {
            return Err("nested quantifier is not allowed".to_string());
        }
        if atom.has_alternation {
            return Err("a quantified group must not contain alternation".to_string());
        }
        if atom.nullable {
            return Err("a quantified group must not match the empty string".to_string());
        }
        Ok(PatternNodeFlags {
            has_quantifier: true,
            has_alternation: atom.has_alternation,
            nullable: atom.nullable || min == 0,
        })
    }

    fn parse_quantifier(&mut self) -> Result<Option<u64>, String> {
        match self.peek() {
            Some(b'*') | Some(b'+') | Some(b'?') => {
                let ch = self.peek();
                self.pos += 1;
                self.consume_lazy_marker();
                Ok(Some(match ch {
                    Some(b'+') => 1,
                    _ => 0,
                }))
            }
            Some(b'{') => {
                let Some((min, max, width)) = self.peek_repetition() else {
                    return Ok(None);
                };
                if min > MAX_REPETITION_COUNT || max.is_some_and(|max| max > MAX_REPETITION_COUNT) {
                    return Err(format!(
                        "repetition count must be at most {MAX_REPETITION_COUNT}"
                    ));
                }
                if max.is_some_and(|max| min > max) {
                    return Err("repetition minimum must not exceed its maximum".to_string());
                }
                self.pos += width;
                self.consume_lazy_marker();
                Ok(Some(min))
            }
            _ => Ok(None),
        }
    }

    fn peek_repetition(&self) -> Option<(u64, Option<u64>, usize)> {
        let bytes = &self.source[self.pos..];
        let mut i = 0;
        if bytes.first() != Some(&b'{') {
            return None;
        }
        i += 1;
        let min_digits_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == min_digits_start {
            return None;
        }
        let min: u64 = std::str::from_utf8(&bytes[min_digits_start..i])
            .ok()?
            .parse()
            .ok()?;
        let mut max: Option<u64> = None;
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
            let max_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i > max_start {
                max = Some(
                    std::str::from_utf8(&bytes[max_start..i])
                        .ok()?
                        .parse()
                        .ok()?,
                );
            }
        }
        if i < bytes.len() && bytes[i] == b'}' {
            i += 1;
            Some((min, max, i))
        } else {
            None
        }
    }

    fn consume_lazy_marker(&mut self) {
        if self.peek() == Some(b'?') {
            self.pos += 1;
        }
    }

    fn parse_atom(&mut self) -> Result<PatternNodeFlags, String> {
        let non_nullable = PatternNodeFlags {
            has_quantifier: false,
            has_alternation: false,
            nullable: false,
        };
        match self.peek() {
            None => Ok(EMPTY_FLAGS),
            Some(b'(') => {
                self.pos += 1;
                if self.peek() == Some(b'?') {
                    if self.source.get(self.pos + 1) == Some(&b':') {
                        self.pos += 2;
                    } else {
                        return Err(
                            "lookaround and other (?...) groups are not allowed".to_string()
                        );
                    }
                }
                let inner = self.parse_alternation(true)?;
                self.pos += 1;
                Ok(inner)
            }
            Some(b'[') => {
                self.parse_character_class()?;
                Ok(non_nullable)
            }
            Some(b'^') | Some(b'$') => {
                self.pos += 1;
                Ok(PatternNodeFlags {
                    has_quantifier: false,
                    has_alternation: false,
                    nullable: true,
                })
            }
            Some(b'\\') => {
                self.parse_escape()?;
                Ok(non_nullable)
            }
            Some(b'{') => {
                if let Some((_, _, width)) = self.peek_repetition() {
                    let _ = width;
                    return Err("repetition without a preceding atom".to_string());
                }
                self.consume_loose_brace();
                Ok(non_nullable)
            }
            Some(b'*') | Some(b'+') | Some(b'?') => {
                Err("repetition without a preceding atom".to_string())
            }
            Some(_) => {
                self.pos += 1;
                Ok(non_nullable)
            }
        }
    }

    fn consume_loose_brace(&mut self) {
        let bytes = &self.source[self.pos..];
        debug_assert_eq!(bytes.first(), Some(&b'{'));
        let mut i = 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i < bytes.len() && bytes[i] == b'}' {
            self.pos += i + 1;
        } else {
            self.pos += 1;
        }
    }

    fn parse_character_class(&mut self) -> Result<(), String> {
        self.pos += 1;
        if self.peek() == Some(b'^') {
            self.pos += 1;
        }
        if self.peek() == Some(b']') {
            self.pos += 1;
        }
        loop {
            match self.peek() {
                None => return Err("unclosed character class".to_string()),
                Some(b']') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'\\') => self.parse_escape()?,
                Some(_) => self.pos += 1,
            }
        }
    }

    fn parse_escape(&mut self) -> Result<(), String> {
        self.pos += 1;
        let Some(esc) = self.peek() else {
            return Err("trailing backslash".to_string());
        };
        if esc.is_ascii_digit() {
            return Err("backreferences are not allowed".to_string());
        }
        if esc == b'k' {
            return Err("named backreferences are not allowed".to_string());
        }
        if esc == b'p' || esc == b'u' || esc == b'x' {
            return Err(format!("unsupported escape \"\\{}\"", esc as char));
        }
        if matches!(
            esc,
            b'd' | b'D'
                | b'w'
                | b'W'
                | b's'
                | b'S'
                | b'b'
                | b'B'
                | b't'
                | b'r'
                | b'f'
                | b'v'
                | b'0'
        ) {
            self.pos += 1;
            return Ok(());
        }
        if esc.is_ascii_alphabetic() {
            return Err(format!("unsupported escape \"\\{}\"", esc as char));
        }
        self.pos += 1;
        Ok(())
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }
}

fn normalize_pattern_for_engine(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len() + 8);
    let mut in_class = false;
    let mut class_just_opened = false;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        match byte {
            b'\\' if i + 1 < bytes.len() => {
                let esc = bytes[i + 1];
                if esc == b'0' {
                    out.push_str("\\x00");
                } else if in_class && esc == b'b' {
                    out.push_str("\\x08");
                } else {
                    out.push(byte as char);
                    out.push(esc as char);
                }
                i += 2;
                class_just_opened = false;
            }
            b'[' => {
                in_class = true;
                class_just_opened = true;
                out.push('[');
                i += 1;
            }
            b']' => {
                if class_just_opened {
                    class_just_opened = false;
                } else {
                    in_class = false;
                }
                out.push(']');
                i += 1;
            }
            b'{' if !in_class => {
                if is_strict_repetition(&bytes[i..]) {
                    let mut end = i;
                    while end < bytes.len() && bytes[end] != b'}' {
                        end += 1;
                    }
                    let group = &source[i..=end.min(bytes.len() - 1)];
                    out.push_str(group);
                    i = end + 1;
                } else {
                    out.push_str("\\{");
                    i += 1;
                }
                class_just_opened = false;
            }
            _ => {
                let Some(ch) = source[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
                class_just_opened = false;
            }
        }
    }
    out
}

fn is_strict_repetition(bytes: &[u8]) -> bool {
    let mut i = 1;
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return false;
    }
    if i < bytes.len() && bytes[i] == b',' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    i < bytes.len() && bytes[i] == b'}'
}

pub fn validate_restricted_pattern(source: &str, flags: Option<&str>) -> Result<(), String> {
    match flags {
        None | Some("") | Some("i") => {}
        Some(_) => return Err("only the \"i\" flag is allowed".to_string()),
    }
    if source.is_empty() {
        return Err("pattern must not be empty".to_string());
    }
    if source.chars().count() > MAX_PATTERN_LENGTH {
        return Err(format!(
            "pattern must be at most {MAX_PATTERN_LENGTH} characters"
        ));
    }
    RestrictedPatternParser::new(source)
        .parse()
        .map_err(|reason| reason)?;
    if compile_pattern(source, flags).is_none() {
        return Err("pattern cannot be compiled".to_string());
    }
    Ok(())
}

fn compile_pattern(source: &str, flags: Option<&str>) -> Option<regex::Regex> {
    let normalized = normalize_pattern_for_engine(source);
    regex::RegexBuilder::new(&normalized)
        .case_insensitive(flags == Some("i"))
        .build()
        .ok()
}


pub fn match_name_pattern(pattern: &ValuePresentationNamePattern, value: &str) -> bool {
    match pattern {
        ValuePresentationNamePattern::Exact { value: exact } => exact == value,
        ValuePresentationNamePattern::Regex { source, flags } => {
            compile_pattern(source, flags.as_deref())
                .map(|regex| regex.is_match(value))
                .unwrap_or(false)
        }
    }
}

pub fn describe_name_pattern(pattern: &ValuePresentationNamePattern) -> String {
    match pattern {
        ValuePresentationNamePattern::Exact { value } => value.clone(),
        ValuePresentationNamePattern::Regex { source, flags } => {
            format!("/{}/{}", source, flags.as_deref().unwrap_or(""))
        }
    }
}
