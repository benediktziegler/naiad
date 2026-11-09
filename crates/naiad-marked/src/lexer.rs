//! marked's lexer (`_Lexer` with `_Tokenizer`), for `gfm` without `breaks` or `pedantic`,
//! without extensions or hooks, and mermaid 12's `markdownToHTML` over its tokens.
//!
//! Positions follow JavaScript where marked computes them from lengths: those lengths are
//! counted in UTF-16 units and turned into byte offsets.

use crate::js::{Match, Re, byte_at_utf16, utf16_len};
use crate::rules;

/// How deeply inline tokens may nest (emphasis in emphasis, links in links).
const DEPTH_LIMIT: usize = 64;

/// The longest markdown [`Marked::to_html`] reads (bytes): marked's lexer is quadratic on
/// some text.
pub const MAX_MARKDOWN: usize = 10_000;

/// The default work budget of a [`Marked`]: regular expression runs, each charged one unit
/// plus one for every 64 bytes of text it is handed.
pub const DEFAULT_BUDGET: u64 = 20_000_000;

/// A token's type, as marked names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Kind {
    Space,
    Code,
    Heading,
    Hr,
    Blockquote,
    List,
    ListItem,
    Html,
    Def,
    Table,
    Paragraph,
    Text,
    Escape,
    Link,
    Image,
    Em,
    Strong,
    Codespan,
    Br,
    Del,
}

impl Kind {
    /// marked's name for the type.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Space => "space",
            Kind::Code => "code",
            Kind::Heading => "heading",
            Kind::Hr => "hr",
            Kind::Blockquote => "blockquote",
            Kind::List => "list",
            Kind::ListItem => "list_item",
            Kind::Html => "html",
            Kind::Def => "def",
            Kind::Table => "table",
            Kind::Paragraph => "paragraph",
            Kind::Text => "text",
            Kind::Escape => "escape",
            Kind::Link => "link",
            Kind::Image => "image",
            Kind::Em => "em",
            Kind::Strong => "strong",
            Kind::Codespan => "codespan",
            Kind::Br => "br",
            Kind::Del => "del",
        }
    }
}

/// A token: its type, source, text and child tokens (inline tokens for paragraphs, headings,
/// block text, emphasis and links; block tokens for blockquotes and list items; items for
/// lists).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The type.
    pub kind: Kind,
    /// The source it was read from.
    pub raw: String,
    /// Its text (the source without its markup, where marked keeps one).
    pub text: String,
    /// Its children.
    pub tokens: Vec<Token>,
    /// The inline queue entry that lexes its children.
    queued: Option<usize>,
}

impl Token {
    fn new(kind: Kind, raw: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind,
            raw: raw.into(),
            text: text.into(),
            tokens: Vec::new(),
            queued: None,
        }
    }
}

/// Lexing stopped: the work budget, a step limit or the depth limit ran out.
#[derive(Debug)]
struct Stop;

type R<T> = Result<T, Stop>;

fn get(rules: &[(&str, &str, &str)], name: &str) -> Re {
    let (_, source, flags) = rules
        .iter()
        .find(|(n, _, _)| *n == name)
        .unwrap_or_else(|| panic!("no marked rule {name}"));
    Re::new(source, flags)
}

macro_rules! rule_set {
    ($name:ident, $table:path, [$($field:ident = $key:literal),* $(,)?]) => {
        struct $name {
            $($field: Re,)*
        }
        impl $name {
            fn new() -> Self {
                Self { $($field: get($table, $key),)* }
            }
        }
    };
}

rule_set!(
    Block,
    rules::BLOCK,
    [
        newline = "newline",
        code = "code",
        fences = "fences",
        heading = "heading",
        hr = "hr",
        blockquote = "blockquote",
        list = "list",
        html = "html",
        def = "def",
        table = "table",
        lheading = "lheading",
        paragraph = "paragraph",
        text = "text",
    ]
);

rule_set!(
    Inline,
    rules::INLINE,
    [
        escape = "escape",
        tag = "tag",
        link = "link",
        reflink = "reflink",
        nolink = "nolink",
        reflink_search = "reflinkSearch",
        em_strong_l = "emStrongLDelim",
        em_strong_r_ast = "emStrongRDelimAst",
        em_strong_r_und = "emStrongRDelimUnd",
        code = "code",
        br = "br",
        del = "del",
        autolink = "autolink",
        url = "url",
        backpedal = "_backpedal",
        text = "text",
        punctuation = "punctuation",
        any_punctuation = "anyPunctuation",
        block_skip = "blockSkip",
    ]
);

rule_set!(
    Other,
    rules::OTHER,
    [
        code_remove_indent = "codeRemoveIndent",
        output_link_replace = "outputLinkReplace",
        indent_code_compensation = "indentCodeCompensation",
        beginning_space = "beginningSpace",
        ending_hash = "endingHash",
        multiple_space = "multipleSpaceGlobal",
        blank_line = "blankLine",
        double_blank_line = "doubleBlankLine",
        blockquote_start = "blockquoteStart",
        blockquote_setext_replace = "blockquoteSetextReplace",
        blockquote_setext_replace2 = "blockquoteSetextReplace2",
        list_is_task = "listIsTask",
        list_replace_task = "listReplaceTask",
        any_line = "anyLine",
        table_delimiter = "tableDelimiter",
        table_align_chars = "tableAlignChars",
        table_row_blank_line = "tableRowBlankLine",
        table_align_right = "tableAlignRight",
        table_align_center = "tableAlignCenter",
        table_align_left = "tableAlignLeft",
        start_a_tag = "startATag",
        end_a_tag = "endATag",
        unicode_alpha_numeric = "unicodeAlphaNumeric",
    ]
);

/// The compiled rules.
struct Rules {
    block: Block,
    inline: Inline,
    other: Other,
    /// `listItemRegex(bull)` for the bullets `*`, `+`, `-`, `1.` and `1)`.
    items: [Re; 5],
    /// The rules that end a list item, by `Math.min(3, indent - 1)`: fences, heading, html,
    /// next bullet and hr.
    item_ends: [[Re; 5]; 4],
}

/// `listItemRegex(bull)`.
fn item_rule(bull: &str) -> Re {
    Re::new(&format!(r"^( {{0,3}}{bull})((?:[\t ][^\n]*)?(?:\n|$))"), "")
}

/// `fencesBeginRegex`, `headingBeginRegex`, `htmlBeginRegex`, `nextBulletRegex` and `hrRegex`
/// for `Math.min(3, indent - 1) = k` (an indent is never 0).
fn item_end_rules(k: usize) -> [Re; 5] {
    [
        Re::new(&format!(r"^ {{0,{k}}}(?:```|~~~)"), ""),
        Re::new(&format!(r"^ {{0,{k}}}#"), ""),
        Re::new(&format!(r"^ {{0,{k}}}<(?:[a-z].*>|!--)"), "i"),
        Re::new(
            &format!("^ {{0,{k}}}(?:[*+-]|\\d{{1,9}}[.)])((?:[ \t][^\\n]*)?(?:\\n|$))"),
            "",
        ),
        Re::new(
            &format!(r"^ {{0,{k}}}((?:- *){{3,}}|(?:_ *){{3,}}|(?:\* *){{3,}})(?:\n+|$)"),
            "",
        ),
    ]
}

/// The rules, compiled on first use and shared after (compiling them takes milliseconds,
/// lexing a label microseconds). They never change, so sharing them changes no output.
fn rules_compiled() -> &'static Rules {
    static RULES: std::sync::OnceLock<Rules> = std::sync::OnceLock::new();
    RULES.get_or_init(|| Rules {
        block: Block::new(),
        inline: Inline::new(),
        other: Other::new(),
        items: [r"\*", r"\+", r"\-", r"\d{1,9}\.", r"\d{1,9}\)"].map(item_rule),
        item_ends: [0, 1, 2, 3].map(item_end_rules),
    })
}

/// marked's lexer, with its compiled rules and a work budget shared by every [`Marked::lex`]
/// and [`Marked::to_html`] call.
pub struct Marked {
    r: &'static Rules,
    budget: u64,
    out: bool,
    // The state of one `lex`.
    links: Vec<String>,
    in_link: bool,
    in_raw_block: bool,
    top: bool,
    queue: Vec<(String, usize)>,
    queued: usize,
    depth: usize,
}

impl std::fmt::Debug for Marked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Marked")
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

impl Default for Marked {
    fn default() -> Self {
        Self::new(DEFAULT_BUDGET)
    }
}

/// `rtrim(str, c)`: `str` without trailing `c`s.
fn rtrim(s: &str, c: char) -> &str {
    s.trim_end_matches(c)
}

/// JavaScript's `String.prototype.trim` white space.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

fn trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// The first line of `s` (`s.split('\n', 1)[0]`).
fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap_or("")
}

/// `s.search(/[^ ]/)`, in UTF-16 units: the first character that is not a space, or -1.
fn non_space(s: &str) -> isize {
    match s.char_indices().find(|&(_, c)| c != ' ') {
        Some((i, _)) => utf16_len(&s[..i]) as isize,
        None => -1,
    }
}

/// `s.slice(n)` for a UTF-16 count `n`.
fn slice_from(s: &str, n: usize) -> &str {
    &s[byte_at_utf16(s, n)..]
}

/// `findClosingBracket(str, '()')`, in UTF-16 units.
fn find_closing_bracket(s: &str) -> isize {
    if !s.contains(')') {
        return -1;
    }
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut level = 0i64;
    let mut i = 0;
    while i < units.len() {
        match units[i] {
            0x5c => i += 1,
            0x28 => level += 1,
            0x29 => {
                level -= 1;
                if level < 0 {
                    return i as isize;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if level > 0 { -2 } else { -1 }
}

/// `splitCells(tableRow, count)`.
fn split_cells(row: &str, count: Option<usize>) -> Vec<String> {
    // `row.replace(/\|/g, (match, offset, str) => …)`: a pipe after an odd number of
    // backslashes stays, others get a space before them.
    let b = row.as_bytes();
    let mut spaced = String::with_capacity(row.len() + 8);
    for (i, c) in row.char_indices() {
        if c == '|' {
            let mut escaped = false;
            let mut k = i;
            while k > 0 && b[k - 1] == b'\\' {
                escaped = !escaped;
                k -= 1;
            }
            spaced.push_str(if escaped { "|" } else { " |" });
        } else {
            spaced.push(c);
        }
    }
    let mut cells: Vec<String> = spaced.split(" |").map(str::to_owned).collect();
    if trim(&cells[0]).is_empty() {
        cells.remove(0);
    }
    if cells.last().is_some_and(|c| trim(c).is_empty()) {
        cells.pop();
    }
    if let Some(count) = count {
        cells.truncate(count);
        while cells.len() < count {
            cells.push(String::new());
        }
    }
    cells
        .into_iter()
        .map(|c| trim(&c).replace("\\|", "|"))
        .collect()
}

impl Marked {
    /// A lexer with a work budget (see [`DEFAULT_BUDGET`]).
    pub fn new(budget: u64) -> Self {
        Self {
            r: rules_compiled(),
            budget,
            out: false,
            links: Vec::new(),
            in_link: false,
            in_raw_block: false,
            top: true,
            queue: Vec::new(),
            queued: 0,
            depth: 0,
        }
    }

    /// Whether the work budget has run out.
    pub fn exhausted(&self) -> bool {
        self.out
    }

    fn charge(&mut self, len: usize) -> R<()> {
        let cost = 1 + (len as u64) / 64;
        if self.out || self.budget < cost {
            self.out = true;
            return Err(Stop);
        }
        self.budget -= cost;
        Ok(())
    }

    /// `marked.lexer(src)`: the tokens, or `None` when the work budget runs out.
    pub fn lex(&mut self, src: &str) -> Option<Vec<Token>> {
        self.links.clear();
        self.in_link = false;
        self.in_raw_block = false;
        self.top = true;
        self.queue.clear();
        self.queued = 0;
        self.depth = 0;
        let r = self.lex_all(src);
        self.queue.clear();
        r.ok()
    }

    fn lex_all(&mut self, src: &str) -> R<Vec<Token>> {
        let src = src.replace("\r\n", "\n").replace('\r', "\n");
        let mut tokens = Vec::new();
        self.block_tokens(&src, &mut tokens, false)?;
        let mut done: Vec<Option<Vec<Token>>> = vec![None; self.queued];
        let mut i = 0;
        while i < self.queue.len() {
            let (text, id) = self.queue[i].clone();
            let mut out = Vec::new();
            self.inline_tokens(&text, &mut out)?;
            done[id] = Some(out);
            i += 1;
        }
        fill(&mut tokens, &mut done);
        Ok(tokens)
    }

    /// `markdownToHTML(markdown, { markdownAutoWrap })`: mermaid 12's HTML for a markdown
    /// label, or `None` when the work budget runs out or the label is longer than
    /// [`MAX_MARKDOWN`].
    pub fn to_html(&mut self, markdown: &str, auto_wrap: bool) -> Option<String> {
        if markdown.len() > MAX_MARKDOWN {
            return None;
        }
        let tokens = self.lex(markdown)?;
        let mut out = String::new();
        for t in &tokens {
            output(t, auto_wrap, &mut out);
        }
        Some(out)
    }

    /// Queues inline lexing of `text` (`lexer.inline`), returning the entry's id.
    fn enqueue(&mut self, text: &str) -> usize {
        let id = self.queued;
        self.queued += 1;
        self.queue.push((text.to_owned(), id));
        id
    }

    fn exec<'h>(&mut self, which: fn(&Self) -> &Re, h: &'h str) -> R<Option<Match<'h>>> {
        self.charge(h.len())?;
        let mut stop = false;
        let m = which(self).exec_at(h, 0, &mut stop);
        if stop {
            return Err(Stop);
        }
        Ok(m)
    }

    fn exec_from<'h>(
        &mut self,
        which: fn(&Self) -> &Re,
        h: &'h str,
        from: usize,
    ) -> R<Option<Match<'h>>> {
        self.charge(h.len() - from)?;
        let mut stop = false;
        let m = which(self).exec_at(h, from, &mut stop);
        if stop {
            return Err(Stop);
        }
        Ok(m)
    }

    fn test(&mut self, which: fn(&Self) -> &Re, h: &str) -> R<bool> {
        self.charge(h.len())?;
        let mut stop = false;
        let t = which(self).test(h, &mut stop);
        if stop {
            return Err(Stop);
        }
        Ok(t)
    }

    fn replace(&mut self, which: fn(&Self) -> &Re, h: &str, rep: &str, global: bool) -> R<String> {
        self.charge(h.len())?;
        let mut stop = false;
        let re = which(self);
        let s = if global {
            re.replace_all(h, rep, &mut stop)
        } else {
            re.replace_first(h, rep, &mut stop)
        };
        if stop {
            return Err(Stop);
        }
        Ok(s)
    }

    /// Runs one of the list rules.
    fn exec_re<'h>(&mut self, re: &Re, h: &'h str) -> R<Option<Match<'h>>> {
        self.charge(h.len())?;
        let mut stop = false;
        let m = re.exec_at(h, 0, &mut stop);
        if stop {
            return Err(Stop);
        }
        Ok(m)
    }

    /// Tests one of the list rules.
    fn test_re(&mut self, re: &Re, h: &str) -> R<bool> {
        self.charge(h.len())?;
        let mut stop = false;
        let t = re.test(h, &mut stop);
        if stop {
            return Err(Stop);
        }
        Ok(t)
    }

    // ---- Block level ----

    fn block_tokens(
        &mut self,
        src: &str,
        tokens: &mut Vec<Token>,
        mut last_paragraph_clipped: bool,
    ) -> R<()> {
        let mut src = src;
        while !src.is_empty() {
            self.charge(0)?;
            // newline
            if let Some(m) = self.exec(|s| &s.r.block.newline, src)?
                && !m.all().is_empty()
            {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                match tokens.last_mut() {
                    Some(last) if raw.len() == 1 => last.raw.push('\n'),
                    _ => tokens.push(Token::new(Kind::Space, raw, "")),
                }
                continue;
            }
            // code
            if let Some(t) = self.code(src)? {
                src = after(src, utf16_len(&t.raw));
                match tokens.last_mut() {
                    Some(last) if matches!(last.kind, Kind::Paragraph | Kind::Text) => {
                        if !last.raw.ends_with('\n') {
                            last.raw.push('\n');
                        }
                        last.raw.push_str(&t.raw);
                        last.text.push('\n');
                        last.text.push_str(&t.text);
                        let text = last.text.clone();
                        self.requeue_last(text);
                    }
                    _ => tokens.push(t),
                }
                continue;
            }
            // fences
            if let Some(m) = self.exec(|s| &s.r.block.fences, src)? {
                let raw = m.all();
                let text = self.indent_code_compensation(raw, m.str(3))?;
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Code, raw, text));
                continue;
            }
            // heading
            if let Some(t) = self.heading(src)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // hr
            if let Some(m) = self.exec(|s| &s.r.block.hr, src)? {
                // marked moves on by the token's raw text, without its line breaks.
                let raw = rtrim(m.all(), '\n');
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Hr, raw, ""));
                continue;
            }
            // blockquote
            if let Some(t) = self.blockquote(src)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // list
            if let Some(t) = self.list(src)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // html
            if let Some(m) = self.exec(|s| &s.r.block.html, src)? {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Html, raw, raw));
                continue;
            }
            // def
            if let Some(m) = self.exec(|s| &s.r.block.def, src)? {
                let raw = m.all().to_owned();
                let label = m.str(1).to_owned();
                src = after(src, utf16_len(&raw));
                match tokens.last_mut() {
                    Some(last) if matches!(last.kind, Kind::Paragraph | Kind::Text) => {
                        if !last.raw.ends_with('\n') {
                            last.raw.push('\n');
                        }
                        last.raw.push_str(&raw);
                        last.text.push('\n');
                        last.text.push_str(&raw);
                        let text = last.text.clone();
                        self.requeue_last(text);
                    }
                    _ => {
                        let tag = self.replace(
                            |s| &s.r.other.multiple_space,
                            &js_lower(&label),
                            " ",
                            true,
                        )?;
                        if !self.links.contains(&tag) {
                            self.links.push(tag);
                            tokens.push(Token::new(Kind::Def, raw, ""));
                        }
                    }
                }
                continue;
            }
            // table
            if let Some(t) = self.table(src)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // lheading
            if let Some(m) = self.exec(|s| &s.r.block.lheading, src)? {
                let raw = m.all();
                let text = m.str(1);
                src = after(src, utf16_len(raw));
                let mut t = Token::new(Kind::Heading, raw, text);
                t.queued = Some(self.enqueue(text));
                tokens.push(t);
                continue;
            }
            // paragraph
            if self.top
                && let Some(m) = self.exec(|s| &s.r.block.paragraph, src)?
            {
                let raw = m.all();
                let cap = m.str(1);
                let text = cap.strip_suffix('\n').unwrap_or(cap);
                let id = self.enqueue(text);
                match tokens.last_mut() {
                    Some(last) if last_paragraph_clipped && last.kind == Kind::Paragraph => {
                        if !last.raw.ends_with('\n') {
                            last.raw.push('\n');
                        }
                        last.raw.push_str(raw);
                        last.text.push('\n');
                        last.text.push_str(text);
                        self.queue.pop();
                        let text = last.text.clone();
                        self.requeue_last(text);
                    }
                    _ => {
                        let mut t = Token::new(Kind::Paragraph, raw, text);
                        t.queued = Some(id);
                        tokens.push(t);
                    }
                }
                // No extensions: the source is never clipped.
                last_paragraph_clipped = false;
                src = after(src, utf16_len(raw));
                continue;
            }
            // text
            if let Some(m) = self.exec(|s| &s.r.block.text, src)? {
                let raw = m.all();
                let id = self.enqueue(raw);
                src = after(src, utf16_len(raw));
                match tokens.last_mut() {
                    Some(last) if last.kind == Kind::Text => {
                        if !last.raw.ends_with('\n') {
                            last.raw.push('\n');
                        }
                        last.raw.push_str(raw);
                        last.text.push('\n');
                        last.text.push_str(raw);
                        self.queue.pop();
                        let text = last.text.clone();
                        self.requeue_last(text);
                    }
                    _ => {
                        let mut t = Token::new(Kind::Text, raw, raw);
                        t.queued = Some(id);
                        tokens.push(t);
                    }
                }
                continue;
            }
            // marked throws "Infinite loop on byte"; the rules always match something.
            return Err(Stop);
        }
        self.top = true;
        Ok(())
    }

    /// `this.inlineQueue.at(-1)!.src = text`.
    fn requeue_last(&mut self, text: String) {
        if let Some(last) = self.queue.last_mut() {
            last.0 = text;
        }
    }

    fn code(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.block.code, src)? else {
            return Ok(None);
        };
        let raw = m.all();
        let text = self.replace(|s| &s.r.other.code_remove_indent, raw, "", true)?;
        Ok(Some(Token::new(Kind::Code, raw, rtrim(&text, '\n'))))
    }

    fn indent_code_compensation(&mut self, raw: &str, text: &str) -> R<String> {
        let Some(m) = self.exec(|s| &s.r.other.indent_code_compensation, raw)? else {
            return Ok(text.to_owned());
        };
        let indent = utf16_len(m.str(1));
        let mut lines = Vec::new();
        for node in text.split('\n') {
            let line = match self.exec(|s| &s.r.other.beginning_space, node)? {
                Some(sp) if utf16_len(sp.all()) >= indent => slice_from(node, indent),
                _ => node,
            };
            lines.push(line);
        }
        Ok(lines.join("\n"))
    }

    fn heading(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.block.heading, src)? else {
            return Ok(None);
        };
        let raw = m.all();
        let mut text = trim(m.str(2)).to_owned();
        if self.test(|s| &s.r.other.ending_hash, &text)? {
            let trimmed = rtrim(&text, '#');
            if trimmed.is_empty() || trimmed.ends_with(' ') {
                text = trim(trimmed).to_owned();
            }
        }
        let mut t = Token::new(Kind::Heading, raw, text.clone());
        t.queued = Some(self.enqueue(&text));
        Ok(Some(t))
    }

    fn blockquote(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.block.blockquote, src)? else {
            return Ok(None);
        };
        let all = m.all();
        let mut lines: Vec<String> = rtrim(all, '\n').split('\n').map(str::to_owned).collect();
        let mut raw = String::new();
        let mut text = String::new();
        let mut tokens: Vec<Token> = Vec::new();
        while !lines.is_empty() {
            let mut in_quote = false;
            let mut current = Vec::new();
            let mut i = 0;
            while i < lines.len() {
                if self.test(|s| &s.r.other.blockquote_start, &lines[i])? {
                    current.push(lines[i].clone());
                    in_quote = true;
                } else if !in_quote {
                    current.push(lines[i].clone());
                } else {
                    break;
                }
                i += 1;
            }
            lines.drain(..i);
            let current_raw = current.join("\n");
            let t = self.replace(
                |s| &s.r.other.blockquote_setext_replace,
                &current_raw,
                "\n    $1",
                true,
            )?;
            let current_text =
                self.replace(|s| &s.r.other.blockquote_setext_replace2, &t, "", true)?;
            raw = if raw.is_empty() {
                current_raw
            } else {
                format!("{raw}\n{current_raw}")
            };
            text = if text.is_empty() {
                current_text.clone()
            } else {
                format!("{text}\n{current_text}")
            };
            let top = self.top;
            self.top = true;
            self.nest()?;
            let r = self.block_tokens(&current_text, &mut tokens, true);
            self.depth -= 1;
            r?;
            self.top = top;
            if lines.is_empty() {
                break;
            }
            match tokens.last().map(|t| t.kind) {
                Some(Kind::Code) => break,
                Some(Kind::Blockquote) => {
                    let old = tokens.pop().expect("a last token");
                    let new_text = format!("{}\n{}", old.raw, lines.join("\n"));
                    self.nest()?;
                    let new = self.blockquote(&new_text);
                    self.depth -= 1;
                    // marked would fail on a continuation that is no blockquote.
                    let Some(new) = new? else { return Err(Stop) };
                    raw = format!("{}{}", drop16(&raw, &old.raw), new.raw);
                    text = format!("{}{}", drop16(&text, &old.text), new.text);
                    tokens.push(new);
                    break;
                }
                Some(Kind::List) => {
                    let old = tokens.pop().expect("a last token");
                    let new_text = format!("{}\n{}", old.raw, lines.join("\n"));
                    self.nest()?;
                    let new = self.list(&new_text);
                    self.depth -= 1;
                    let Some(new) = new? else { return Err(Stop) };
                    raw = format!("{}{}", drop16(&raw, &old.raw), new.raw);
                    text = format!("{}{}", drop16(&text, &old.raw), new.raw);
                    lines = after(&new_text, utf16_len(&new.raw))
                        .split('\n')
                        .map(str::to_owned)
                        .collect();
                    tokens.push(new);
                    continue;
                }
                _ => {}
            }
        }
        let mut t = Token::new(Kind::Blockquote, raw, text);
        t.tokens = tokens;
        Ok(Some(t))
    }

    fn nest(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > DEPTH_LIMIT {
            self.depth -= 1;
            return Err(Stop);
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn list(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.block.list, src)? else {
            return Ok(None);
        };
        let bull = trim(m.str(1));
        let item: &'static Re = &self.r.items[match bull {
            "*" => 0,
            "+" => 1,
            "-" => 2,
            b if b.ends_with('.') => 3,
            _ => 4,
        }];
        let mut list_raw = String::new();
        let mut items: Vec<Token> = Vec::new();
        let mut loose = false;
        let mut ends_with_blank_line = false;
        let mut src = src;
        while !src.is_empty() {
            let mut end_early = false;
            let Some(cap) = self.exec_re(item, src)? else {
                break;
            };
            if self.test(|s| &s.r.block.hr, src)? {
                break;
            }
            let mut raw = cap.all().to_owned();
            let cap1 = cap.str(1).to_owned();
            let cap2 = cap.str(2).to_owned();
            src = after(src, utf16_len(&raw));
            let mut line = expand_leading_tabs(first_line(&cap2));
            let mut next_line = first_line(src).to_owned();
            let mut blank_line = trim(&line).is_empty();
            let mut item_contents = String::new();
            let mut indent: usize;
            if blank_line {
                indent = utf16_len(&cap1) + 1;
            } else {
                let n = non_space(&cap2);
                indent = if n > 4 { 1 } else { n.max(0) as usize };
                item_contents = slice_from(&line, indent).to_owned();
                indent += utf16_len(&cap1);
            }
            if blank_line && self.test(|s| &s.r.other.blank_line, &next_line)? {
                raw.push_str(&next_line);
                raw.push('\n');
                src = src.get(next_line.len() + 1..).unwrap_or("");
                end_early = true;
            }
            if !end_early {
                let [fences, heading, html, next_bullet, hr] =
                    &self.r.item_ends[indent.saturating_sub(1).min(3)];
                while !src.is_empty() {
                    self.charge(0)?;
                    let raw_line = first_line(src).to_owned();
                    next_line = raw_line.clone();
                    let without_tabs = next_line.replace('\t', "    ");
                    if self.test_re(fences, &next_line)?
                        || self.test_re(heading, &next_line)?
                        || self.test_re(html, &next_line)?
                        || self.test_re(next_bullet, &next_line)?
                        || self.test_re(hr, &next_line)?
                    {
                        break;
                    }
                    if non_space(&without_tabs) >= indent as isize || trim(&next_line).is_empty() {
                        item_contents.push('\n');
                        item_contents.push_str(slice_from(&without_tabs, indent));
                    } else {
                        if blank_line {
                            break;
                        }
                        if non_space(&line.replace('\t', "    ")) >= 4 {
                            break;
                        }
                        if self.test_re(fences, &line)?
                            || self.test_re(heading, &line)?
                            || self.test_re(hr, &line)?
                        {
                            break;
                        }
                        item_contents.push('\n');
                        item_contents.push_str(&next_line);
                    }
                    if !blank_line && trim(&next_line).is_empty() {
                        blank_line = true;
                    }
                    raw.push_str(&raw_line);
                    raw.push('\n');
                    src = src.get(raw_line.len() + 1..).unwrap_or("");
                    line = slice_from(&without_tabs, indent).to_owned();
                }
            }
            if !loose {
                if ends_with_blank_line {
                    loose = true;
                } else if self.test(|s| &s.r.other.double_blank_line, &raw)? {
                    ends_with_blank_line = true;
                }
            }
            if self.test(|s| &s.r.other.list_is_task, &item_contents)? {
                item_contents =
                    self.replace(|s| &s.r.other.list_replace_task, &item_contents, "", false)?;
            }
            list_raw.push_str(&raw);
            items.push(Token::new(Kind::ListItem, raw, item_contents));
        }
        let Some(last) = items.last_mut() else {
            return Ok(None);
        };
        last.raw = last.raw.trim_end_matches(js_space).to_owned();
        last.text = last.text.trim_end_matches(js_space).to_owned();
        let list_raw = list_raw.trim_end_matches(js_space).to_owned();
        for item in &mut items {
            self.top = false;
            let mut tokens = Vec::new();
            self.nest()?;
            let r = self.block_tokens(&item.text.clone(), &mut tokens, false);
            self.depth -= 1;
            r?;
            if !loose {
                let mut multiple = false;
                for t in tokens.iter().filter(|t| t.kind == Kind::Space) {
                    if self.test(|s| &s.r.other.any_line, &t.raw)? {
                        multiple = true;
                        break;
                    }
                }
                loose = multiple;
            }
            item.tokens = tokens;
        }
        let mut t = Token::new(Kind::List, list_raw, "");
        t.tokens = items;
        Ok(Some(t))
    }

    fn table(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.block.table, src)? else {
            return Ok(None);
        };
        let (raw, c1, c2) = (m.all(), m.str(1), m.str(2));
        let c3 = m.get(3);
        if !self.test(|s| &s.r.other.table_delimiter, c2)? {
            return Ok(None);
        }
        let headers = split_cells(c1, None);
        let aligns = self.replace(|s| &s.r.other.table_align_chars, c2, "", true)?;
        let aligns: Vec<&str> = aligns.split('|').collect();
        let rows: Vec<String> = match c3 {
            Some(c3) if !trim(c3).is_empty() => self
                .replace(|s| &s.r.other.table_row_blank_line, c3, "", false)?
                .split('\n')
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        if headers.len() != aligns.len() {
            return Ok(None);
        }
        for a in &aligns {
            // The alignments are not drawn; marked tests them in order.
            let _ = self.test(|s| &s.r.other.table_align_right, a)?
                || self.test(|s| &s.r.other.table_align_center, a)?
                || self.test(|s| &s.r.other.table_align_left, a)?;
        }
        for h in &headers {
            self.enqueue(h);
        }
        for row in &rows {
            for cell in split_cells(row, Some(headers.len())) {
                self.enqueue(&cell);
            }
        }
        Ok(Some(Token::new(Kind::Table, raw, "")))
    }

    // ---- Inline level ----

    #[allow(clippy::too_many_lines)]
    fn inline_tokens(&mut self, src: &str, tokens: &mut Vec<Token>) -> R<()> {
        self.nest()?;
        let r = self.inline_tokens_in(src, tokens);
        self.depth -= 1;
        r
    }

    fn mask(&mut self, src: &str) -> R<String> {
        let mut masked = src.to_owned();
        if !self.links.is_empty() {
            let mut at = 0;
            while at <= masked.len() {
                let Some(m) = self.exec_from(|s| &s.r.inline.reflink_search, &masked, at)? else {
                    break;
                };
                let (s, e) = (m.start(), m.end());
                let all = m.all();
                let inner = &all[all.rfind('[').map_or(0, |i| i + 1)..all.len() - 1];
                if self.links.iter().any(|l| l == inner) {
                    let n = utf16_len(all) - 2;
                    let rep = format!("[{}]", "a".repeat(n));
                    masked = format!("{}{}{}", &masked[..s], rep, &masked[e..]);
                    at = s + rep.len();
                } else {
                    at = e.max(s + 1);
                }
                at = ceil_char(&masked, at);
            }
        }
        let mut at = 0;
        while at <= masked.len() {
            let Some(m) = self.exec_from(|s| &s.r.inline.any_punctuation, &masked, at)? else {
                break;
            };
            let (s, e) = (m.start(), m.end());
            masked = format!("{}++{}", &masked[..s], &masked[e..]);
            at = s + 2;
        }
        let mut at = 0;
        while at <= masked.len() {
            let Some(m) = self.exec_from(|s| &s.r.inline.block_skip, &masked, at)? else {
                break;
            };
            let (s, e) = (m.start(), m.end());
            let offset = m.get(2).map_or(0, str::len);
            let n = utf16_len(m.all()).saturating_sub(offset + 2);
            let rep = format!("[{}]", "a".repeat(n));
            masked = format!("{}{}{}", &masked[..s + offset], rep, &masked[e..]);
            at = ceil_char(&masked, (s + offset + rep.len()).max(s + 1));
        }
        Ok(masked)
    }

    #[allow(clippy::too_many_lines)]
    fn inline_tokens_in(&mut self, src: &str, tokens: &mut Vec<Token>) -> R<()> {
        let masked = self.mask(src)?;
        let whole = src;
        let mut src = src;
        let mut keep_prev = false;
        let mut prev: Option<char> = None;
        // marked slices the masked text to the last `src.length` UTF-16 units (minus the
        // left delimiter): `consumed` counts the units `src` has moved on, and `(mpos,
        // munits)` is a cursor into the masked text at `max(0, masked − src)` units. (An
        // escaped character past U+FFFF masks to fewer units, so the two can drift apart, as
        // in marked.)
        let masked16 = utf16_len(&masked);
        let whole16 = utf16_len(whole);
        let (mut seen, mut consumed) = (0usize, 0usize);
        let (mut mpos, mut munits) = (0usize, 0usize);
        while !src.is_empty() {
            self.charge(0)?;
            let at = whole.len() - src.len();
            consumed += utf16_len(&whole[seen..at]);
            seen = at;
            let target = (masked16 + consumed).saturating_sub(whole16);
            if target > munits {
                mpos = advance(&masked, mpos, target - munits);
                munits = target;
            }
            if !keep_prev {
                prev = None;
            }
            keep_prev = false;
            // escape
            if let Some(m) = self.exec(|s| &s.r.inline.escape, src)? {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Escape, raw, m.str(1)));
                continue;
            }
            // tag
            if let Some(m) = self.exec(|s| &s.r.inline.tag, src)? {
                let raw = m.all();
                if !self.in_link && self.test(|s| &s.r.other.start_a_tag, raw)? {
                    self.in_link = true;
                } else if self.in_link && self.test(|s| &s.r.other.end_a_tag, raw)? {
                    self.in_link = false;
                }
                if !self.in_raw_block && pre_script_tag(raw, false) {
                    self.in_raw_block = true;
                } else if self.in_raw_block && pre_script_tag(raw, true) {
                    self.in_raw_block = false;
                }
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Html, raw, raw));
                continue;
            }
            // link
            if let Some(t) = self.link(src)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // reflink, nolink
            if let Some(t) = self.reflink(src)? {
                src = after(src, utf16_len(&t.raw));
                match tokens.last_mut() {
                    Some(last) if t.kind == Kind::Text && last.kind == Kind::Text => {
                        last.raw.push_str(&t.raw);
                        last.text.push_str(&t.text);
                    }
                    _ => tokens.push(t),
                }
                continue;
            }
            // em & strong
            // How far the slice start is before the cursor (when the masked text is shorter
            // than what is left of `src`).
            let behind = (whole16 - consumed).saturating_sub(masked16);
            if let Some(t) = self.em_strong(src, &masked[mpos..], behind, prev)? {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // code
            if let Some(m) = self.exec(|s| &s.r.inline.code, src)? {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Codespan, raw, m.str(2).replace('\n', " ")));
                continue;
            }
            // br
            if let Some(m) = self.exec(|s| &s.r.inline.br, src)? {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                tokens.push(Token::new(Kind::Br, raw, ""));
                continue;
            }
            // del
            if let Some(m) = self.exec(|s| &s.r.inline.del, src)? {
                let raw = m.all();
                let text = m.str(2).to_owned();
                src = after(src, utf16_len(raw));
                let mut t = Token::new(Kind::Del, raw, text.clone());
                self.inline_tokens(&text, &mut t.tokens)?;
                tokens.push(t);
                continue;
            }
            // autolink
            if let Some(m) = self.exec(|s| &s.r.inline.autolink, src)? {
                let raw = m.all();
                let text = m.str(1);
                src = after(src, utf16_len(raw));
                let mut t = Token::new(Kind::Link, raw, text);
                t.tokens.push(Token::new(Kind::Text, text, text));
                tokens.push(t);
                continue;
            }
            // url
            if !self.in_link
                && let Some(t) = self.url(src)?
            {
                src = after(src, utf16_len(&t.raw));
                tokens.push(t);
                continue;
            }
            // text
            if let Some(m) = self.exec(|s| &s.r.inline.text, src)? {
                let raw = m.all();
                src = after(src, utf16_len(raw));
                if let Some(c) = raw.chars().next_back()
                    && c != '_'
                {
                    // `raw.slice(-1)` is half of a surrogate pair for characters past U+FFFF,
                    // which is neither a letter, a number nor punctuation.
                    prev = Some(if c.len_utf16() == 2 { '\u{ffff}' } else { c });
                }
                keep_prev = true;
                match tokens.last_mut() {
                    Some(last) if last.kind == Kind::Text => {
                        last.raw.push_str(raw);
                        last.text.push_str(raw);
                    }
                    _ => tokens.push(Token::new(Kind::Text, raw, raw)),
                }
                continue;
            }
            return Err(Stop);
        }
        Ok(())
    }

    fn output_link(&mut self, cap0: &str, cap1: &str, raw: &str) -> R<Token> {
        let text = self.replace(|s| &s.r.other.output_link_replace, cap1, "$1", true)?;
        let kind = if cap0.starts_with('!') {
            Kind::Image
        } else {
            Kind::Link
        };
        self.in_link = true;
        let mut t = Token::new(kind, raw, text.clone());
        let r = self.inline_tokens(&text, &mut t.tokens);
        self.in_link = false;
        r?;
        Ok(t)
    }

    fn link(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.inline.link, src)? else {
            return Ok(None);
        };
        let mut cap0 = m.all().to_owned();
        let cap1 = m.str(1).to_owned();
        let cap2 = m.str(2);
        let trimmed = trim(cap2);
        if trimmed.starts_with('<') {
            if !trimmed.ends_with('>') {
                return Ok(None);
            }
            let without = &trimmed[..trimmed.len() - 1];
            let slashes = without.len() - rtrim(without, '\\').len();
            // marked counts the sliced `>` too: `length - rtrim(…).length` is even when the
            // number of backslashes is odd.
            if !slashes.is_multiple_of(2) {
                return Ok(None);
            }
        } else {
            let last = find_closing_bracket(cap2);
            if last == -2 {
                return Ok(None);
            }
            if last > -1 {
                let start = if cap0.starts_with('!') { 5 } else { 4 };
                let len = start + utf16_len(&cap1) + last as usize;
                cap0 = trim(&cap0[..byte_at_utf16(&cap0, len)]).to_owned();
            }
        }
        let raw = cap0.clone();
        Ok(Some(self.output_link(&cap0, &cap1, &raw)?))
    }

    fn reflink(&mut self, src: &str) -> R<Option<Token>> {
        let m = match self.exec(|s| &s.r.inline.reflink, src)? {
            Some(m) => m,
            None => match self.exec(|s| &s.r.inline.nolink, src)? {
                Some(m) => m,
                None => return Ok(None),
            },
        };
        let all = m.all();
        let name = m.get(2).filter(|s| !s.is_empty()).unwrap_or(m.str(1));
        let name = self.replace(|s| &s.r.other.multiple_space, name, " ", true)?;
        if !self.links.contains(&js_lower(&name)) {
            let c = all.chars().next().map(String::from).unwrap_or_default();
            return Ok(Some(Token::new(Kind::Text, c.clone(), c)));
        }
        let cap1 = m.str(1).to_owned();
        let all = all.to_owned();
        Ok(Some(self.output_link(&all, &cap1, &all)?))
    }

    fn em_strong(
        &mut self,
        src: &str,
        masked: &str,
        behind: usize,
        prev: Option<char>,
    ) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.inline.em_strong_l, src)? else {
            return Ok(None);
        };
        if m.get(3).is_some() && prev.is_some_and(|c| self.unicode_alnum(c)) {
            return Ok(None);
        }
        let next = m.get(1).or(m.get(2)).unwrap_or("");
        let punct = match prev {
            Some(c) => {
                let mut b = [0; 4];
                let s = c.encode_utf8(&mut b);
                self.exec(|s| &s.r.inline.punctuation, s)?.is_some()
            }
            None => false,
        };
        if !(next.is_empty() || prev.is_none() || punct) {
            return Ok(None);
        }
        let all0 = m.all();
        let l_length = all0.chars().count() - 1;
        let mut delim_total = l_length as i64;
        let mut mid_delim_total = 0i64;
        let ast = all0.starts_with('*');
        // `maskedSrc.slice(-1 * src.length + lLength)`: `masked` starts `behind` units after
        // the last `src.length` units (clamped at the start of the text).
        let masked = &masked[byte_at_utf16(masked, l_length.saturating_sub(behind))..];
        let mut at = 0;
        while at <= masked.len() {
            let found = if ast {
                self.exec_from(|s| &s.r.inline.em_strong_r_ast, masked, at)?
            } else {
                self.exec_from(|s| &s.r.inline.em_strong_r_und, masked, at)?
            };
            let Some(r) = found else {
                break;
            };
            at = if r.end() > r.start() {
                r.end()
            } else {
                // JavaScript's `exec` does not move past an empty match; marked's loop would
                // spin. The rules never match empty text.
                return Err(Stop);
            };
            let Some(r_delim) = (1..=6).find_map(|i| r.get(i)) else {
                continue;
            };
            let mut r_length = r_delim.chars().count() as i64;
            if r.get(3).is_some() || r.get(4).is_some() {
                delim_total += r_length;
                continue;
            } else if (r.get(5).is_some() || r.get(6).is_some())
                && l_length % 3 != 0
                && (l_length as i64 + r_length) % 3 == 0
            {
                mid_delim_total += r_length;
                continue;
            }
            delim_total -= r_length;
            if delim_total > 0 {
                continue;
            }
            r_length = r_length.min(r_length + delim_total + mid_delim_total);
            let last_char_length = r.all().chars().next().map_or(0, char::len_utf16);
            let index = utf16_len(&masked[..r.start()]);
            let end = (l_length + index + last_char_length) as i64 + r_length;
            let raw = &src[..byte_at_utf16(src, end.max(0) as usize)];
            let (kind, text) = if l_length.min(r_length.max(0) as usize) % 2 == 1 {
                (Kind::Em, js_slice(raw, 1))
            } else {
                (Kind::Strong, js_slice(raw, 2))
            };
            let mut t = Token::new(kind, raw, text.clone());
            self.inline_tokens(&text, &mut t.tokens)?;
            return Ok(Some(t));
        }
        Ok(None)
    }

    fn unicode_alnum(&self, c: char) -> bool {
        let mut b = [0; 4];
        let mut stop = false;
        self.r
            .other
            .unicode_alpha_numeric
            .test(c.encode_utf8(&mut b), &mut stop)
    }

    fn url(&mut self, src: &str) -> R<Option<Token>> {
        let Some(m) = self.exec(|s| &s.r.inline.url, src)? else {
            return Ok(None);
        };
        let mut cap0 = m.all().to_owned();
        if m.get(2) != Some("@") {
            loop {
                let prev = cap0.clone();
                cap0 = self
                    .exec(|s| &s.r.inline.backpedal, &prev)?
                    .map_or(String::new(), |b| b.all().to_owned());
                if prev == cap0 {
                    break;
                }
            }
        }
        if cap0.is_empty() {
            // marked would return an empty token and loop; text takes the character.
            return Ok(None);
        }
        let mut t = Token::new(Kind::Link, cap0.clone(), cap0.clone());
        t.tokens.push(Token::new(Kind::Text, cap0.clone(), cap0));
        Ok(Some(t))
    }
}

/// `src.substring(n)` for `n` UTF-16 units: empty past the end.
fn after(src: &str, n: usize) -> &str {
    &src[byte_at_utf16(src, n)..]
}

/// `s.substring(0, s.length - cut.length)`, in UTF-16 units.
fn drop16<'a>(s: &'a str, cut: &str) -> &'a str {
    let keep = utf16_len(s).saturating_sub(utf16_len(cut));
    &s[..byte_at_utf16(s, keep)]
}

/// The byte offset `units` UTF-16 units after byte `from` of `s`.
fn advance(s: &str, from: usize, units: usize) -> usize {
    from + byte_at_utf16(&s[from..], units)
}

/// `raw.slice(n, -n)`, in UTF-16 units.
fn js_slice(raw: &str, n: usize) -> String {
    let len = utf16_len(raw);
    if len <= 2 * n {
        return String::new();
    }
    let (a, b) = (byte_at_utf16(raw, n), byte_at_utf16(raw, len - n));
    raw[a..b].to_owned()
}

/// The first character boundary of `s` at or after `i`.
fn ceil_char(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// `line.replace(/^\t+/, t => ' '.repeat(3 * t.length))`.
fn expand_leading_tabs(line: &str) -> String {
    let tabs = line.len() - line.trim_start_matches('\t').len();
    format!("{}{}", " ".repeat(3 * tabs), &line[tabs..])
}

/// `/^<(pre|code|kbd|script)(\s|>)/i` and its closing form.
fn pre_script_tag(raw: &str, closing: bool) -> bool {
    let rest = if closing {
        raw.strip_prefix("</")
    } else {
        raw.strip_prefix('<')
    };
    let Some(rest) = rest else {
        return false;
    };
    ["pre", "code", "kbd", "script"].iter().any(|t| {
        rest.len() > t.len()
            && rest.as_bytes()[..t.len()].eq_ignore_ascii_case(t.as_bytes())
            && rest[t.len()..]
                .chars()
                .next()
                .is_some_and(|c| c == '>' || js_space(c))
    })
}

/// JavaScript's `toLowerCase`.
fn js_lower(s: &str) -> String {
    s.to_lowercase()
}

/// Gives every token its queued inline tokens.
fn fill(tokens: &mut [Token], done: &mut [Option<Vec<Token>>]) {
    for t in tokens {
        if let Some(id) = t.queued
            && let Some(inline) = done.get_mut(id).and_then(Option::take)
        {
            t.tokens = inline;
        }
        fill(&mut t.tokens, done);
    }
}

/// `markdownToHTML`'s `output(node)`.
fn output(t: &Token, auto_wrap: bool, out: &mut String) {
    let children = |out: &mut String| {
        for c in &t.tokens {
            output(c, auto_wrap, out);
        }
    };
    match t.kind {
        Kind::Text => {
            let mut rest = t.text.as_str();
            while let Some(i) = rest.find('\n') {
                push_text(&rest[..i], auto_wrap, out);
                out.push_str("<br/>");
                rest = rest[i + 1..].trim_start_matches(' ');
            }
            push_text(rest, auto_wrap, out);
        }
        Kind::Strong => {
            out.push_str("<strong>");
            children(out);
            out.push_str("</strong>");
        }
        Kind::Em => {
            out.push_str("<em>");
            children(out);
            out.push_str("</em>");
        }
        Kind::Paragraph => {
            out.push_str("<p>");
            children(out);
            out.push_str("</p>");
        }
        Kind::Space => {}
        Kind::Html | Kind::Escape => out.push_str(&t.text),
        _ => out.push_str(&t.raw),
    }
}

fn push_text(s: &str, auto_wrap: bool, out: &mut String) {
    if auto_wrap {
        out.push_str(s);
    } else {
        out.push_str(&s.replace(' ', "&nbsp;"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(md: &str) -> String {
        Marked::default().to_html(md, true).expect("in budget")
    }

    #[test]
    fn writes_mermaid_12_html() {
        assert_eq!(html("Hello"), "<p>Hello</p>");
        assert_eq!(
            html("a **b** *c*"),
            "<p>a <strong>b</strong> <em>c</em></p>"
        );
        assert_eq!(html("a\n  b"), "<p>a<br/>b</p>");
        assert_eq!(html("a\n\nb"), "<p>a</p><p>b</p>");
        assert_eq!(html("# Title"), "# Title");
        assert_eq!(html("- one\n- two"), "- one\n- two");
        assert_eq!(html("`code` \\*"), "<p>`code` *</p>");
        assert_eq!(html("[x](http://a)"), "<p>[x](http://a)</p>");
        assert_eq!(html("<b>x</b>"), "<p><b>x</b></p>");
        assert_eq!(html(""), "");
    }

    #[test]
    fn stops_at_its_limits() {
        // Too long to read as markdown.
        let long = "a".repeat(MAX_MARKDOWN + 1);
        assert_eq!(Marked::default().to_html(&long, true), None);
        // Nesting past the depth limit.
        let deep = format!("{}a{}", "> ".repeat(DEPTH_LIMIT + 2), "");
        assert_eq!(Marked::default().to_html(&deep, true), None);
        // A budget that runs out stays out.
        let mut m = Marked::new(50);
        assert_eq!(m.to_html(&"*a* ".repeat(200), true), None);
        assert!(m.exhausted());
        assert_eq!(m.to_html("a", true), None);
        // Deep but in budget: emphasis inside emphasis.
        let nested = format!("{}a{}", "*_".repeat(20), "_*".repeat(20));
        assert!(Marked::default().to_html(&nested, true).is_some());
    }

    #[test]
    fn rules_compile() {
        let _ = Marked::default();
    }
}
