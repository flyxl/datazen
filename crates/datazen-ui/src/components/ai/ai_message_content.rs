
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{LoopSpec, Span};

use super::ai_code_block::AiCodeBlock;
use super::ai_code_block_state::{AiCodeBlockProps, AiCodeBlockState, SqlDialect};

#[derive(Clone, Debug, PartialEq)]
pub enum MessageSegment {
    Text { content: String },
    Code { language: String, code: String },
}

pub fn parse_message_segments(src: &str) -> Vec<MessageSegment> {
    if src.is_empty() {
        return Vec::new();
    }
    let bytes = src.as_bytes();
    let mut segments: Vec<MessageSegment> = Vec::new();
    let mut text_start = 0usize;
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] != b"```" {
            i += 1;
            continue;
        }
        let mut j = i + 3;
        let lang_start = j;
        while j < bytes.len()
            && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_' || bytes[j] == b'-')
        {
            j += 1;
        }
        let language = src[lang_start..j].to_ascii_lowercase();
        while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() && bytes[j] != b'\n' {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'\n' {
            i += 1;
            continue;
        }
        j += 1;
        let code_start = j;
        let mut close = None;
        let mut k = j;
        while k + 3 <= bytes.len() {
            if &bytes[k..k + 3] == b"```" {
                close = Some(k);
                break;
            }
            k += 1;
        }
        let code_end = match close {
            Some(c) => c,
            None => {
                i += 1;
                continue;
            }
        };
        let after = code_end + 3;
        if text_start < i {
            segments.push(MessageSegment::Text {
                content: src[text_start..i].to_owned(),
            });
        }
        let code = src[code_start..code_end].trim_end().to_owned();
        segments.push(MessageSegment::Code { language, code });
        text_start = after;
        i = after;
    }
    if text_start < src.len() {
        segments.push(MessageSegment::Text {
            content: src[text_start..].to_owned(),
        });
    }
    segments
}

#[derive(Clone, Debug)]
enum Block {
    Paragraph(String),
    Heading { level: u8, text: String },
    Bullet(Vec<String>),
    Ordered { first: u64, items: Vec<String> },
    Quote(String),
    Rule,
}

fn parse_blocks(src: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut bullet: Vec<String> = Vec::new();
    let mut ordered: Option<(u64, Vec<String>)> = None;
    let mut quote: Vec<&str> = Vec::new();

    fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>) {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(paragraph.join("\n")));
            paragraph.clear();
        }
    }
    fn flush_lists(
        blocks: &mut Vec<Block>,
        bullet: &mut Vec<String>,
        ordered: &mut Option<(u64, Vec<String>)>,
    ) {
        if !bullet.is_empty() {
            blocks.push(Block::Bullet(std::mem::take(bullet)));
        }
        if let Some((first, items)) = ordered.take() {
            blocks.push(Block::Ordered { first, items });
        }
    }
    fn flush_quote(blocks: &mut Vec<Block>, quote: &mut Vec<&str>) {
        if !quote.is_empty() {
            blocks.push(Block::Quote(quote.join("\n")));
            quote.clear();
        }
    }

    for raw_line in src.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_lists(&mut blocks, &mut bullet, &mut ordered);
            flush_quote(&mut blocks, &mut quote);
            continue;
        }
        if is_rule_line(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_lists(&mut blocks, &mut bullet, &mut ordered);
            flush_quote(&mut blocks, &mut quote);
            blocks.push(Block::Rule);
            continue;
        }
        if let Some((level, rest)) = heading_level(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_lists(&mut blocks, &mut bullet, &mut ordered);
            flush_quote(&mut blocks, &mut quote);
            blocks.push(Block::Heading {
                level,
                text: rest.trim().to_owned(),
            });
            continue;
        }
        if let Some(rest) = line.strip_prefix('>') {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_lists(&mut blocks, &mut bullet, &mut ordered);
            quote.push(rest.trim_start());
            continue;
        }
        if let Some(rest) = bullet_item(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_quote(&mut blocks, &mut quote);
            if let Some((first, items)) = ordered.take() {
                blocks.push(Block::Ordered { first, items });
            }
            bullet.push(rest.to_owned());
            continue;
        }
        if let Some((n, rest)) = ordered_item(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_quote(&mut blocks, &mut quote);
            if !bullet.is_empty() {
                blocks.push(Block::Bullet(std::mem::take(&mut bullet)));
            }
            match ordered.as_mut() {
                Some((_, items)) => items.push(rest.to_owned()),
                None => {
                    ordered = Some((n, vec![rest.to_owned()]));
                }
            }
            continue;
        }
        flush_lists(&mut blocks, &mut bullet, &mut ordered);
        flush_quote(&mut blocks, &mut quote);
        paragraph.push(line);
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    flush_lists(&mut blocks, &mut bullet, &mut ordered);
    flush_quote(&mut blocks, &mut quote);
    blocks
}

fn is_rule_line(line: &str) -> bool {
    let t = line.trim();
    for marker in ['-', '*', '_'] {
        if t.len() >= 3 && t.chars().all(|c| c == marker) {
            return true;
        }
    }
    false
}

fn heading_level(line: &str) -> Option<(u8, &str)> {
    let mut level = 0usize;
    let bytes = line.as_bytes();
    while level < bytes.len() && bytes[level] == b'#' {
        level += 1;
    }
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &line[level..];
    if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
        Some((level as u8, rest))
    } else {
        None
    }
}

fn bullet_item(line: &str) -> Option<&str> {
    for marker in ['-', '*', '+'] {
        if let Some(after) = line.strip_prefix(marker) {
            if let Some(item) = after.strip_prefix(' ') {
                return Some(item);
            }
        }
    }
    None
}

fn ordered_item(line: &str) -> Option<(u64, &str)> {
    let digits_end = line
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(line.len());
    if digits_end == 0 || digits_end > 9 {
        return None;
    }
    let after = line.get(digits_end..digits_end + 2)?;
    if after != ". " {
        return None;
    }
    let n = line[..digits_end].parse::<u64>().ok()?;
    let rest = line.get(digits_end + 2..)?;
    Some((n, rest))
}

struct Inlined {
    content: String,
    spans: Vec<Span>,
    links: Vec<rune::Link>,
}

struct InlineCtx<'a> {
    k: &'a Kit,
    citations: Option<&'a [String]>,
}

fn inline_parse(src: &str, ctx: &InlineCtx<'_>) -> Inlined {
    let mut out = String::with_capacity(src.len());
    let mut spans: Vec<Span> = Vec::new();
    let mut links: Vec<rune::Link> = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() && is_inline_marker(bytes[i + 1]) {
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if (b == b'*' && starts_with_at(bytes, i, b"**"))
            || (b == b'_' && starts_with_at(bytes, i, b"__"))
        {
            let marker = if b == b'*' { "**" } else { "__" };
            if let Some(end) = find_marker(bytes, i + 2, marker).filter(|&e| e > i + 2) {
                let inner = &src[i + 2..end];
                let start = out.len();
                out.push_str(inner);
                spans.push(Span::new(start, out.len()).bold());
                i = end + 2;
                continue;
            }
        }
        if b == b'*' || b == b'_' {
            if let Some(end) =
                find_marker(bytes, i + 1, if b == b'*' { "*" } else { "_" }).filter(|&e| e > i + 1)
            {
                let inner = &src[i + 1..end];
                let start = out.len();
                out.push_str(inner);
                spans.push(Span::new(start, out.len()).italic());
                i = end + 1;
                continue;
            }
        }
        if b == b'~' && starts_with_at(bytes, i, b"~~") {
            if let Some(end) = find_marker(bytes, i + 2, "~~").filter(|&e| e > i + 2) {
                out.push_str(&src[i + 2..end]);
                i = end + 2;
                continue;
            }
        }
        if b == b'`' {
            if let Some(end) = find_marker(bytes, i + 1, "`").filter(|&e| e > i + 1) {
                let inner = &src[i + 1..end];
                let start = out.len();
                out.push_str(inner);
                spans.push(Span::new(start, out.len()).mono().bg(ctx.k.c.layer_01, 1.0));
                i = end + 1;
                continue;
            }
        }
        if b == b'[' {
            if let Some(reference) = citation_at(src, i) {
                let allowed = ctx
                    .citations
                    .is_some_and(|refs| refs.iter().any(|r| r == &reference));
                if allowed {
                    let start = out.len();
                    let label = format!("[{reference}]");
                    out.push_str(&label);
                    spans.push(
                        Span::new(start, out.len())
                            .color(ctx.k.c.text_accent)
                            .underline(ctx.k.c.text_accent),
                    );
                    links.push(
                        rune::Link::new(start..out.len(), format!("memory-{reference}"))
                            .label(format!("memory citation {reference}")),
                    );
                    i += label.len();
                    continue;
                }
            }
            if let Some((label, url)) = markdown_link_at(src, i) {
                let start = out.len();
                out.push_str(&label);
                spans.push(
                    Span::new(start, out.len())
                        .color(ctx.k.c.text_accent)
                        .underline(ctx.k.c.text_accent),
                );
                links.push(rune::Link::new(start..out.len(), url.clone()).label(label.clone()));
                i += label.len() + url.len() + 4;
                continue;
            }
        }
        let ch_len = utf8_len_at(bytes, i);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&src[i..end]);
        i = end;
    }
    Inlined {
        content: out,
        spans,
        links,
    }
}

fn is_inline_marker(b: u8) -> bool {
    matches!(b, b'*' | b'_' | b'`' | b'~' | b'[' | b']' | b'\\')
}

fn starts_with_at(bytes: &[u8], i: usize, needle: &[u8]) -> bool {
    bytes[i..].starts_with(needle)
}

fn find_marker(bytes: &[u8], from: usize, marker: &str) -> Option<usize> {
    let m = marker.as_bytes();
    let mut k = from;
    while k + m.len() <= bytes.len() {
        if &bytes[k..k + m.len()] == m {
            return Some(k);
        }
        k += 1;
    }
    None
}

fn utf8_len_at(bytes: &[u8], i: usize) -> usize {
    let b = bytes[i];
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

fn citation_at(src: &str, i: usize) -> Option<String> {
    let bytes = src.as_bytes();
    let mut j = i + 1;
    if j >= bytes.len() || bytes[j] != b'M' {
        return None;
    }
    j += 1;
    let digits_start = j;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j == digits_start || j >= bytes.len() || bytes[j] != b']' {
        return None;
    }
    Some(src[i + 1..j].to_owned())
}

fn markdown_link_at(src: &str, i: usize) -> Option<(String, String)> {
    let close = find_marker(src.as_bytes(), i + 1, "]")?;
    if close <= i + 1 {
        return None;
    }
    let label = &src[i + 1..close];
    if label.contains('[') {
        return None;
    }
    let bytes = src.as_bytes();
    let mut j = close + 1;
    if j >= bytes.len() || bytes[j] != b'(' {
        return None;
    }
    j += 1;
    let url_start = j;
    while j < bytes.len() && bytes[j] != b')' {
        j += 1;
    }
    if j >= bytes.len() || j == url_start {
        return None;
    }
    let url = &src[url_start..j];
    if url.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    Some((label.to_owned(), url.to_owned()))
}

pub struct AiMessageCodeWiring<S: 'static> {
    pub toggle_fullscreen: Rc<dyn Fn(usize, &mut S)>,
    pub set_dialect: Rc<dyn Fn(usize, &mut S, SqlDialect)>,
    pub toggle_dialect_open: Rc<dyn Fn(usize, &mut S)>,
    pub close_dialect: Rc<dyn Fn(usize, &mut S)>,
    pub copy_pressed: Rc<dyn Fn(usize, &mut S) -> u64>,
}

impl<S: 'static> Clone for AiMessageCodeWiring<S> {
    fn clone(&self) -> Self {
        Self {
            toggle_fullscreen: Rc::clone(&self.toggle_fullscreen),
            set_dialect: Rc::clone(&self.set_dialect),
            toggle_dialect_open: Rc::clone(&self.toggle_dialect_open),
            close_dialect: Rc::clone(&self.close_dialect),
            copy_pressed: Rc::clone(&self.copy_pressed),
        }
    }
}

pub struct AiMessageContent<S: 'static> {
    content: String,
    wiring: AiMessageCodeWiring<S>,
    sql_dialect: Option<SqlDialect>,
    is_streaming: bool,
    memory_references: Option<Vec<String>>,
    key: String,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiMessageContent<S> {
        on_insert_sql(&mut S, String);
        on_run_code(&mut S, String, String);
        on_new_query(&mut S, String);
        on_copy_code(&mut S, String, u64);
        on_cite_memory(&mut S, String);
        on_open_link(&mut S, String);
    }
}

impl<S: 'static> AiMessageContent<S> {
    pub fn new(content: impl Into<String>, wiring: AiMessageCodeWiring<S>) -> Self {
        Self {
            content: content.into(),
            wiring,
            sql_dialect: None,
            is_streaming: false,
            memory_references: None,
            callbacks: Default::default(),
            key: "ai-message-content".to_string(),
        }
    }

    pub fn sql_dialect(mut self, sql_dialect: impl AsRef<str>) -> Self {
        self.sql_dialect = SqlDialect::from_value(sql_dialect.as_ref());
        self
    }

    crate::ui::setters! {
        pub is_streaming: bool;
        pub memory_references: Vec<String> => Some;
        pub key: impl Into<String> => Into::into;
    }

    pub fn build(self, slots: &[AiCodeBlockState], dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let segments = parse_message_segments(&self.content);
        let mut root = col().key(self.key.clone()).fit_width();
        if self.is_streaming {
            root = root.looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
        }
        if segments.is_empty() {
            return root;
        }
        let mut code_index = 0usize;
        for (seg_n, segment) in segments.into_iter().enumerate() {
            match segment {
                MessageSegment::Text { content } => {
                    let trimmed = content.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let key = format!("{}-text-{}", self.key, seg_n);
                    let mut text_col = col().key(key).fit_width().gap(4.0);
                    for (block_n, block) in parse_blocks(trimmed).into_iter().enumerate() {
                        text_col = text_col.child(self.block_el(&k, block, block_n));
                    }
                    root = root.child(text_col);
                }
                MessageSegment::Code { language, code } => {
                    let idx = code_index;
                    code_index += 1;
                    let props = AiCodeBlockProps {
                        language,
                        code,
                        sql_dialect: self.sql_dialect.unwrap_or_default(),
                        show_actions: true,
                        is_streaming: self.is_streaming,
                    };
                    let toggle_fs = self.wiring.toggle_fullscreen.clone();
                    let set_dialect = self.wiring.set_dialect.clone();
                    let toggle_open = self.wiring.toggle_dialect_open.clone();
                    let close_dialect = self.wiring.close_dialect.clone();
                    let copy_pressed = self.wiring.copy_pressed.clone();
                    let mut block = AiCodeBlock::<S>::new(
                        props,
                        |_s: &S| AiCodeBlockState::default(),
                        move |s: &mut S| toggle_fs(idx, s),
                        move |s: &mut S, dialect| set_dialect(idx, s, dialect),
                        move |s: &mut S| toggle_open(idx, s),
                        move |s: &mut S| close_dialect(idx, s),
                        move |s: &mut S| copy_pressed(idx, s),
                    )
                    .key(format!("{}-code-{}", self.key, idx));
                    if let Some(on_insert_sql) = self.callbacks.on_insert_sql.clone() {
                        block = block.on_insert_sql(move |s: &mut S, code: String| {
                            on_insert_sql(s, code);
                        });
                    }
                    if let Some(on_run_code) = self.callbacks.on_run_code.clone() {
                        block =
                            block.on_run_code(move |s: &mut S, code: String, language: String| {
                                on_run_code(s, code, language);
                            });
                    }
                    if let Some(on_new_query) = self.callbacks.on_new_query.clone() {
                        block = block.on_new_query(move |s: &mut S, code: String| {
                            on_new_query(s, code);
                        });
                    }
                    if let Some(on_copy) = self.callbacks.on_copy_code.clone() {
                        block = block.on_copy(move |s: &mut S, code: String, request: u64| {
                            on_copy(s, code, request);
                        });
                    }
                    let slot = slots.get(idx).cloned().unwrap_or_default();
                    root = root.child(block.build_in_transcript(&slot, dark, layer));
                }
            }
        }
        root
    }

    fn block_el(&self, k: &Kit, block: Block, n: usize) -> El {
        let ctx = InlineCtx {
            k,
            citations: self.memory_references.as_deref(),
        };
        match block {
            Block::Paragraph(src) => {
                let el = self.text_el(k, inline_parse(&src, &ctx));
                el.key(format!("{}-p-{n}", self.key))
            }
            Block::Heading { level, text: src } => {
                let inlined = inline_parse(&src, &ctx);
                let font = match level {
                    1 => k.ty.text_small,
                    2 => k.ty.text_small_medium,
                    _ => k.ty.text_xsmall,
                };
                let start = 0usize;
                let end = inlined.content.len();
                let mut spans = inlined.spans;
                spans.push(Span::new(start, end).bold());
                self.text_el(
                    k,
                    Inlined {
                        content: inlined.content,
                        spans,
                        links: inlined.links,
                    },
                )
                .font(font)
                .key(format!("{}-h{level}-{n}", self.key))
            }
            Block::Bullet(items) => {
                let mut list =
                    crate::ui::layout::flexible_stack(format!("{}-bullet-{n}", self.key), 2.0);
                for (item_n, item) in items.into_iter().enumerate() {
                    list = list.child(self.list_row(k, "•".to_owned(), item, &ctx, n, item_n));
                }
                list
            }
            Block::Ordered { first, items } => {
                let mut list =
                    crate::ui::layout::flexible_stack(format!("{}-ordered-{n}", self.key), 2.0);
                for (item_n, item) in items.into_iter().enumerate() {
                    let number = first + item_n as u64;
                    list =
                        list.child(self.list_row(k, format!("{number}."), item, &ctx, n, item_n));
                }
                list
            }
            Block::Quote(src) => {
                let inlined = inline_parse(&src, &ctx);
                let quoted = self
                    .text_el(k, inlined)
                    .color(k.c.text_muted)
                    .key(format!("{}-q-{n}", self.key));
                crate::ui::layout::flexible_column(format!("{}-quote-{n}", self.key))
                    .pl(12.0)
                    .child(quoted)
            }
            Block::Rule => crate::ui::layout::full_column(format!("{}-rule-{n}", self.key))
                .h(1.0)
                .fill(k.c.border_base),
        }
    }

    fn list_row(
        &self,
        k: &Kit,
        marker: String,
        item: String,
        ctx: &InlineCtx<'_>,
        block_n: usize,
        item_n: usize,
    ) -> El {
        let label = self.text_el(k, inline_parse(&item, ctx));
        crate::ui::layout::flexible_row(format!("{}-li-{block_n}-{item_n}", self.key))
            .gap(6.0)
            .child(
                typography::caption(k, marker)
                    .key(format!("{}-li-marker-{block_n}-{item_n}", self.key)),
            )
            .child(label.key(format!("{}-li-label-{block_n}-{item_n}", self.key)))
    }

    fn text_el(&self, k: &Kit, inlined: Inlined) -> El {
        let mut el = typography::compact(k, inlined.content).wrap();
        if !inlined.spans.is_empty() {
            el = el.spans(inlined.spans);
        }
        for link in inlined.links {
            el = el.link(link);
        }
        if self.callbacks.on_cite_memory.is_some() || self.callbacks.on_open_link.is_some() {
            let on_cite = self.callbacks.on_cite_memory.clone();
            let on_open = self.callbacks.on_open_link.clone();
            el = el.on_link(move |s: &mut S, id: &str, _tx: &mut Tx| {
                if let Some(reference) = id.strip_prefix("memory-") {
                    if let Some(on_cite) = on_cite.clone() {
                        on_cite(s, reference.to_owned());
                    }
                } else if let Some(on_open) = on_open.clone() {
                    on_open(s, id.to_owned());
                }
            });
        }
        el
    }
}
