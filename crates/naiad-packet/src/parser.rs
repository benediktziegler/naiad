// Ported from @mermaid-js/parser 2.0.1, `src/language/packet/packet.langium` and the common
// value converter, and from mermaid 12.3.0, `src/diagrams/packet/parser.ts` (`populate`,
// `getNextFittingBlock`), `src/diagrams/packet/detector.ts` and
// `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The packet parser. Mermaid 12 parses with Langium, then lays the blocks into rows; any
//! lexer or parser error, or an error `populate` throws, fails the diagram.

use naiad_core::jsnum::{parse_number, to_string as js};
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::langium::{Common, common_value, convert_string};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents};
use naiad_core::{Diagnostic, Range};

use crate::config::PacketConfig;
use crate::lexer::{Kind, Token, lex};
use crate::model::{Block, PacketModel};

/// v12's `maxPacketSize`: rows beyond it are dropped.
pub const MAX_ROWS: usize = 10_000;

/// naiad's own limit (v12 has none): the most blocks the rows may hold, split blocks counted
/// once per row.
pub const NODE_LIMIT: usize = 50_000;

/// naiad's own limit (v12 has none): the most label bytes the rows may hold, split blocks
/// counted once per row (each piece repeats the label in the model and the SVG).
pub const TEXT_LIMIT: usize = 4_000_000;

/// Whether `src` is a packet diagram, as v12's detector sees it (`/^\s*packet(-beta)?/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("packet")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Header => "`packet`",
        Kind::Minus => "`-`",
        Kind::Plus => "`+`",
        Kind::Colon => "`:`",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Int => "a number",
        Kind::Str => "a string",
        Kind::Newline => "a line break",
        Kind::Eof => "the end of the text",
    }
}

/// A block as written: `start[-end]` or `+bits`, and its label.
struct Written {
    start: Option<f64>,
    end: Option<f64>,
    bits: Option<f64>,
    label: String,
    range: Range,
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
    fn range_of(&self, start: usize, end: usize) -> Range {
        self.cleaned.range(start, end)
    }

    fn range(&self, t: &Token) -> Range {
        self.range_of(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != Kind::Eof {
            self.at += 1;
        }
        t
    }

    fn image(&self, t: &Token) -> &str {
        &self.text[t.span.0..t.span.1]
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", describe(t.kind)),
            self.range(t),
        )
    }

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, what))
        }
    }

    /// An `INT`'s value (Langium's `Number(image)`).
    fn int(&mut self) -> Result<f64, Diagnostic> {
        let t = self.expect(Kind::Int, "a number")?;
        Ok(parse_number(self.image(&t)))
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                while self.peek().kind == Kind::Newline {
                    self.bump();
                }
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    /// `Packet`: the header, then titles, blocks and blank lines.
    fn packet(&mut self, model: &mut PacketModel) -> Result<Vec<Written>, Diagnostic> {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
        self.expect(Kind::Header, "`packet`")?;
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        let mut blocks = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Newline => {
                    self.bump();
                }
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
                    self.bump();
                    let common = match t.kind {
                        Kind::Title => Common::Title,
                        Kind::AccTitle => Common::AccTitle,
                        _ => Common::AccDescr,
                    };
                    let v = common_value(common, self.image(&t));
                    match t.kind {
                        Kind::Title => title = Some(v),
                        Kind::AccTitle => acc_title = Some(v),
                        _ => acc_descr = Some(v),
                    }
                    self.eol()?;
                }
                Kind::Int | Kind::Plus => {
                    let first = self.peek();
                    let (mut start, mut end, mut bits) = (None, None, None);
                    if t.kind == Kind::Int {
                        start = Some(self.int()?);
                        if self.peek().kind == Kind::Minus {
                            self.bump();
                            end = Some(self.int()?);
                        }
                    } else {
                        self.bump();
                        bits = Some(self.int()?);
                    }
                    self.expect(Kind::Colon, "`:`")?;
                    let s = self.expect(Kind::Str, "a quoted string")?;
                    let label = convert_string(self.image(&s));
                    let range = self.range_of(first.span.0, s.span.1);
                    self.eol()?;
                    blocks.push(Written {
                        start,
                        end,
                        bits,
                        label,
                        range,
                    });
                }
                _ => return Err(self.unexpected(&t, "a block, `title`, `accTitle` or `accDescr`")),
            }
        }
        // populateCommonDb sets what is not empty.
        if let Some(d) = acc_descr.filter(|s| !s.is_empty()) {
            model.acc_descr = drop_continuation_indents(&d);
        }
        if let Some(t) = acc_title.filter(|s| !s.is_empty()) {
            model.acc_title = t.trim_start_matches(is_space).to_owned();
        }
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            model.title = t;
        }
        Ok(blocks)
    }
}

fn invalid(message: String, range: Range) -> Diagnostic {
    Diagnostic::error("PACKET_BLOCK", message, range)
}

/// `populate`: lays the blocks into rows of `bitsPerRow` bits, splitting blocks that cross a
/// row's end, and checks that they follow each other.
fn populate(
    blocks: Vec<Written>,
    bits_per_row: f64,
    model: &mut PacketModel,
) -> Result<(), Diagnostic> {
    let mut last_bit = -1.0;
    let mut word: Vec<Block> = Vec::new();
    let mut row = 1.0;
    let mut count = 0;
    let mut text = 0;
    for b in blocks {
        if let (Some(s), Some(e)) = (b.start, b.end)
            && e < s
        {
            return Err(invalid(
                format!(
                    "Packet block {} - {} is invalid. End must be greater than start.",
                    js(s),
                    js(e)
                ),
                b.range,
            ));
        }
        let mut start = b.start.unwrap_or(last_bit + 1.0);
        if start != last_bit + 1.0 {
            return Err(invalid(
                format!(
                    "Packet block {} - {} is not contiguous. It should start from {}.",
                    js(start),
                    js(b.end.unwrap_or(start)),
                    js(last_bit + 1.0)
                ),
                b.range,
            ));
        }
        if b.bits == Some(0.0) {
            return Err(invalid(
                format!(
                    "Packet block {} is invalid. Cannot have a zero bit field.",
                    js(start)
                ),
                b.range,
            ));
        }
        let end = b.end.unwrap_or(start + b.bits.unwrap_or(1.0) - 1.0);
        let mut bits = b.bits.unwrap_or(end - start + 1.0);
        let mut label = b.label;
        last_bit = end;
        while word.len() as f64 <= bits_per_row + 1.0 && model.words.len() < MAX_ROWS {
            // getNextFittingBlock.
            if start > end {
                return Err(invalid(
                    format!(
                        "Block start {} is greater than block end {}.",
                        js(start),
                        js(end)
                    ),
                    b.range,
                ));
            }
            let fits = end + 1.0 <= row * bits_per_row;
            let row_end = row * bits_per_row - 1.0;
            let row_start = row * bits_per_row;
            count += 1;
            text += label.len();
            if count > NODE_LIMIT || text > TEXT_LIMIT {
                return Err(Diagnostic::error(
                    "NODE_LIMIT",
                    format!(
                        "The packet has more than {NODE_LIMIT} blocks or {TEXT_LIMIT} bytes of \
                         labels (a block split over rows counts once per row)."
                    ),
                    b.range,
                ));
            }
            let block = if fits {
                Block {
                    start,
                    end,
                    bits,
                    // The last piece: the loop ends here.
                    label: std::mem::take(&mut label),
                }
            } else {
                Block {
                    start,
                    end: row_end,
                    bits: row_end - start,
                    label: label.clone(),
                }
            };
            let block_end = block.end;
            word.push(block);
            if block_end + 1.0 == row * bits_per_row {
                model.words.push(std::mem::take(&mut word));
                row += 1.0;
            }
            if fits {
                break;
            }
            bits = end - row_start;
            start = row_start;
        }
    }
    if !word.is_empty() {
        model.words.push(word);
    }
    Ok(())
}

/// Parses a packet diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &PacketConfig,
) -> (Option<PacketModel>, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let cleaned = clean(src, pre);
    // v12 hands the parser the cleaned text with a line break after it.
    let text = format!("{}\n", cleaned.text);
    let mut model = PacketModel::default();
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        model.title.clone_from(title);
    }
    let tokens = match lex(&text) {
        Ok(t) => t,
        Err(e) => {
            let c = text[e.at..].chars().next().unwrap_or(' ');
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character {c:?}."),
                cleaned.range(e.at, e.at + c.len_utf8()),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
    };
    let result = p
        .packet(&mut model)
        .and_then(|blocks| populate(blocks, config.bits_per_row, &mut model));
    match result {
        Ok(()) => (Some(model), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_at_the_end_stays_inside_the_source() {
        // Found by fuzzing: the line break v12 appends ended the range past the source.
        for src in ["packet\n  0-5000", "packet\n  0-1: \"a\"\n  +"] {
            let (_, diagnostics) = parse(src, None, &PacketConfig::default());
            assert!(!diagnostics.is_empty(), "{src:?}");
            for d in diagnostics {
                assert!(
                    d.range.start <= d.range.end && d.range.end <= src.len(),
                    "{d:?}"
                );
            }
        }
    }

    fn words(src: &str, bits_per_row: f64) -> Vec<Vec<(f64, f64, f64)>> {
        let config = PacketConfig {
            bits_per_row,
            ..PacketConfig::default()
        };
        let (m, d) = parse(src, None, &config);
        assert!(d.is_empty(), "{d:?}");
        m.unwrap()
            .words
            .iter()
            .map(|w| w.iter().map(|b| (b.start, b.end, b.bits)).collect())
            .collect()
    }

    #[test]
    fn splits_blocks_over_rows() {
        assert_eq!(
            words("packet\n0-9: \"a\"\n+30: \"b\"\n", 16.0),
            [
                vec![(0.0, 9.0, 10.0), (10.0, 15.0, 5.0)],
                vec![(16.0, 31.0, 15.0)],
                vec![(32.0, 39.0, 7.0)],
            ]
        );
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("packet\n1: \"a\"", "PACKET_BLOCK"),
            ("packet\n5-1: \"a\"", "PACKET_BLOCK"),
            ("packet\n+0: \"a\"", "PACKET_BLOCK"),
            ("packet\n0: a", "UNEXPECTED_CHARACTER"),
            ("packet\n0 \"a\"", "UNEXPECTED"),
        ] {
            let (m, d) = parse(src, None, &PacketConfig::default());
            assert!(m.is_none(), "{src}");
            assert_eq!(d.last().unwrap().code, code, "{src}");
        }
    }
}
