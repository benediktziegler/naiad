// Ported from @mermaid-js/parser 2.0.1, `src/language/eventmodeling/eventmodeling.langium`,
// and from mermaid 12.3.0, `src/diagrams/eventmodeling/parser.ts`,
// `src/diagrams/eventmodeling/db.ts` (`setAst`), `src/diagrams/eventmodeling/detector.ts`,
// `src/diagrams/common/populateCommonDb.ts` and `src/diagrams/common/commonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The event model parser. Mermaid 12 parses with Langium (any lexer or parser error fails the
//! diagram), then `setAst` rejects a frame id used twice.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::{
    Cleaned, clean_keeping_comments, drop_continuation_indents, encode_entities,
};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::lexer::{Kind, Token, lex};
use crate::model::{DataEntity, EventModel, Frame, Gwt, Note};

/// naiad's own limit (v12 has none): the most frames an event model may have.
pub const NODE_LIMIT: usize = 5_000;

/// naiad's own limit (v12 has none): the most data text, in bytes, the boxes may show in all
/// (a data block counts once for each frame that names it).
pub const TEXT_LIMIT: usize = 2_000_000;

/// Whether `src` is an event model, as v12's detector sees it (`/^\s*eventmodeling/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("eventmodeling")
}

const ENTITY_TYPES: &[&str] = &[
    "rmo",
    "readmodel",
    "ui",
    "cmd",
    "command",
    "evt",
    "event",
    "pcr",
    "processor",
];

const DATA_TYPES: &[&str] = &[
    "json", "jsobj", "figma", "salt", "uri", "md", "html", "text",
];

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        self.cleaned.range(t.span.0, t.span.1)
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

    fn is_keyword(&self, t: &Token, words: &[&str]) -> bool {
        t.kind == Kind::Keyword && words.contains(&self.image(t))
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        let found = match t.kind {
            Kind::Eof => "the end of the text".to_owned(),
            _ => format!("`{}`", self.image(t).trim()),
        };
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {found}."),
            self.range(t),
        )
    }

    fn expect(&mut self, kind: Kind, expected: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, expected))
        }
    }

    fn keyword(&mut self, words: &[&str], expected: &str) -> Result<String, Diagnostic> {
        let t = self.peek();
        if self.is_keyword(&t, words) {
            self.bump();
            Ok(self.image(&t).to_owned())
        } else {
            Err(self.unexpected(&t, expected))
        }
    }

    /// `QualifiedName: EM_ID ('.' EM_ID)*`, a data type rule: the tokens' text joined.
    fn qualified_name(&mut self) -> Result<String, Diagnostic> {
        let t = self.expect(Kind::Id, "a name")?;
        let mut name = self.image(&t).to_owned();
        while self.is_keyword(&self.peek(), &["."]) {
            self.bump();
            let t = self.expect(Kind::Id, "a name")?;
            name.push('.');
            name.push_str(self.image(&t));
        }
        Ok(name)
    }

    /// `('`' dataType=EmDataType '`')?`.
    fn data_type(&mut self) -> Result<Option<String>, Diagnostic> {
        if !self.is_keyword(&self.peek(), &["`"]) {
            return Ok(None);
        }
        self.bump();
        let ty = self.keyword(DATA_TYPES, "a data type")?;
        self.keyword(&["`"], "`` ` ``")?;
        Ok(Some(ty))
    }

    /// `EmDataBlock`: the data type and the block.
    fn data_block(&mut self) -> Result<(Option<String>, String), Diagnostic> {
        let ty = self.data_type()?;
        let t = self.expect(Kind::DataBlock, "a data block")?;
        Ok((ty, self.image(&t).to_owned()))
    }

    /// `EmTimeFrame` and `EmResetFrame`, after their keyword.
    fn frame(&mut self, reset: bool) -> Result<Frame, Diagnostic> {
        let id = self.expect(Kind::Fid, "a frame id")?;
        let entity_type = self.keyword(ENTITY_TYPES, "an entity type")?;
        let entity = self.qualified_name()?;
        let mut sources = Vec::new();
        while self.is_keyword(&self.peek(), &["->>"]) {
            self.bump();
            let t = self.expect(Kind::Fid, "a frame id")?;
            sources.push(self.image(&t).to_owned());
        }
        let mut data_reference = None;
        if self.is_keyword(&self.peek(), &["[["]) {
            self.bump();
            let t = self.expect(Kind::Id, "a data name")?;
            data_reference = Some(self.image(&t).to_owned());
            self.keyword(&["]]"], "`]]`")?;
        }
        let mut data_type = None;
        let mut data_inline = None;
        let next = self.peek();
        if next.kind == Kind::DataInline || self.is_keyword(&next, &["`"]) {
            data_type = self.data_type()?;
            let t = self.expect(Kind::DataInline, "inline data")?;
            data_inline = Some(self.image(&t).to_owned());
        }
        Ok(Frame {
            reset,
            name: self.image(&id).to_owned(),
            entity_type,
            entity,
            sources,
            data_reference,
            data_type,
            data_inline,
            range: self.range(&id),
        })
    }

    /// `EmGwtStatement+`: the statements' names.
    fn statements(&mut self) -> Result<Vec<String>, Diagnostic> {
        let mut out = Vec::new();
        loop {
            self.keyword(ENTITY_TYPES, "an entity type")?;
            let t = self.expect(Kind::Id, "a name")?;
            out.push(self.image(&t).to_owned());
            if !self.is_keyword(&self.peek(), ENTITY_TYPES) {
                return Ok(out);
            }
        }
    }

    /// `EventModel: 'eventmodeling' (accDescr=… | accTitle=… | title=… | modelEntities+=… |
    /// frames+=… | dataEntities+=… | noteEntities+=… | gwtEntities+=…)*`.
    fn model(&mut self, model: &mut EventModel) -> Result<(), Diagnostic> {
        self.keyword(&["eventmodeling"], "`eventmodeling`")?;
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Title => title = Some(self.image(&t).to_owned()),
                Kind::AccTitle => acc_title = Some(self.image(&t).to_owned()),
                Kind::AccDescr => acc_descr = Some(self.image(&t).to_owned()),
                Kind::Keyword => match self.image(&t) {
                    "entity" => {
                        self.bump();
                        let name = self.qualified_name()?;
                        model.entities.push(name);
                        continue;
                    }
                    w @ ("tf" | "timeframe" | "rf" | "resetframe") => {
                        if model.frames.len() >= NODE_LIMIT {
                            return Err(Diagnostic::error(
                                "NODE_LIMIT",
                                format!("The event model has more than {NODE_LIMIT} frames."),
                                self.range(&t),
                            ));
                        }
                        let reset = w.starts_with('r');
                        self.bump();
                        let frame = self.frame(reset)?;
                        model.frames.push(frame);
                        continue;
                    }
                    "data" => {
                        self.bump();
                        let name = self.expect(Kind::Id, "a data name")?;
                        let name = self.image(&name).to_owned();
                        let (data_type, block) = self.data_block()?;
                        model.data.push(DataEntity {
                            name,
                            data_type,
                            block,
                        });
                        continue;
                    }
                    "note" => {
                        self.bump();
                        let frame = self.expect(Kind::Fid, "a frame id")?;
                        let frame = self.image(&frame).to_owned();
                        let (data_type, block) = self.data_block()?;
                        model.notes.push(Note {
                            frame,
                            data_type,
                            block,
                        });
                        continue;
                    }
                    "gwt" => {
                        self.bump();
                        let frame = self.expect(Kind::Fid, "a frame id")?;
                        let frame = self.image(&frame).to_owned();
                        self.keyword(&["given"], "`given`")?;
                        let given = self.statements()?;
                        let mut when = Vec::new();
                        if self.is_keyword(&self.peek(), &["when"]) {
                            self.bump();
                            when = self.statements()?;
                        }
                        self.keyword(&["then"], "`then`")?;
                        let then = self.statements()?;
                        model.gwts.push(Gwt {
                            frame,
                            given,
                            when,
                            then,
                        });
                        continue;
                    }
                    _ => return Err(self.unexpected(&t, "a statement or the end of the text")),
                },
                _ => return Err(self.unexpected(&t, "a statement or the end of the text")),
            }
            self.bump();
        }
        // populateCommonDb sets what is not empty, through commonDb's setters, which sanitize.
        if let Some(d) = acc_descr.filter(|s| !s.is_empty()) {
            model.acc_descr = drop_continuation_indents(&purify(&d));
        }
        if let Some(t) = acc_title.filter(|s| !s.is_empty()) {
            model.acc_title = purify(&t).trim_start_matches(is_space).to_owned();
        }
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            model.title = purify(&t);
        }
        Ok(())
    }
}

/// [`TEXT_LIMIT`]: the data the frames show, each referenced block once per frame.
fn check_text(model: &EventModel) -> Option<Diagnostic> {
    let mut blocks: HashMap<&str, usize> = HashMap::new();
    for d in &model.data {
        blocks.entry(d.name.as_str()).or_insert(d.block.len());
    }
    let mut total = 0usize;
    for f in &model.frames {
        total += f.data_inline.as_ref().map_or(0, String::len);
        total += f
            .data_reference
            .as_deref()
            .and_then(|r| blocks.get(r))
            .copied()
            .unwrap_or(0);
        if total > TEXT_LIMIT {
            return Some(Diagnostic::error(
                "TEXT_LIMIT",
                format!("The event model's boxes show more than {TEXT_LIMIT} bytes of data."),
                f.range,
            ));
        }
    }
    None
}

/// `setAst`: a frame id may be used once.
fn check_duplicates(model: &EventModel) -> Option<Diagnostic> {
    let mut seen = HashSet::new();
    model.frames.iter().find_map(|f| {
        (!seen.insert(f.name.as_str())).then(|| {
            Diagnostic::error(
                "EVENTMODELING_DUPLICATE_FRAME",
                format!("Duplicate event modeling frame ID {:?}.", f.name),
                f.range,
            )
        })
    })
}

/// Parses an event model. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics
/// come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<EventModel>, Vec<Diagnostic>) {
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
    // The DB keeps comments (`preserveCommentsWhenParsing`), so v12 parses the text with them.
    let cleaned = encode_entities(&clean_keeping_comments(src, pre));
    // v12 hands the parser the encoded text with a line break after it.
    let text = format!("{}\n", cleaned.text);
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
    // v12's `db.clear()` runs after the front matter set the title, so an event model has none.
    let mut model = EventModel::default();
    if let Err(d) = p.model(&mut model) {
        diagnostics.push(d);
        return (None, diagnostics);
    }
    if let Some(d) = check_duplicates(&model).or_else(|| check_text(&model)) {
        diagnostics.push(d);
        return (None, diagnostics);
    }
    (Some(model), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(src: &str) -> EventModel {
        let (m, d) = parse(src, None);
        assert!(
            d.iter().all(|d| d.severity != naiad_core::Severity::Error),
            "{d:?}"
        );
        m.unwrap()
    }

    fn error(src: &str) -> String {
        let (m, d) = parse(src, None);
        assert!(m.is_none());
        d.last().unwrap().code.clone()
    }

    #[test]
    fn reads_frames() {
        let m = model("eventmodeling\n  tf 01 ui shop . Cart ->> 02 ->> 3 [[D]] `json` {x}\n");
        let f = &m.frames[0];
        assert_eq!(f.entity, "shop.Cart");
        assert_eq!(f.sources, ["02", "3"]);
        assert_eq!(f.data_reference.as_deref(), Some("D"));
        assert_eq!(f.data_type.as_deref(), Some("json"));
        assert_eq!(f.data_inline.as_deref(), Some("{x}"));
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("eventmodeling\n  title x", "UNEXPECTED"),
            (
                "eventmodeling\n  tf 01 ui A\n  rf 01 evt B",
                "EVENTMODELING_DUPLICATE_FRAME",
            ),
            ("eventmodeling\n  tf 01 ui Café", "UNEXPECTED_CHARACTER"),
            ("eventmodeling\n  gwt 01 given evt A", "UNEXPECTED"),
            ("event", "UNEXPECTED"),
        ] {
            assert_eq!(error(src), code, "{src}");
        }
    }
}
