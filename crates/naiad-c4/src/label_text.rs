// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/label-text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The texts C4 draws, as the label handler reads them (spec #1368): each a field of an item
//! (a markdown string when the parser marked it) or one line joined from fixed words and fields.

use naiad_core::text::{LabelSource, Markup};

use crate::model::Bag;

/// A field's text: without its backticks when it is a markdown string.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldText {
    pub text: String,
    pub markdown: bool,
}

/// One part of a joined line: fixed words, or a field.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Fixed(String),
    Field(FieldText),
}

/// A text C4 draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    /// One field (or plain text).
    One(FieldText),
    /// Parts joined into one line.
    Line(Vec<Part>),
}

impl Text {
    /// Plain text, never markdown.
    pub fn plain(text: &str) -> Text {
        Text::One(FieldText {
            text: text.to_owned(),
            markdown: false,
        })
    }
}

/// Field `field` of `item`, whose value is `value`, as drawn; none when it is unset.
pub fn field_text(item: &Bag, field: &str, value: Option<&str>) -> Option<FieldText> {
    let value = value?;
    Some(if item.is_markdown(field) {
        FieldText {
            text: value
                .get(1..value.len().saturating_sub(1))
                .unwrap_or("")
                .to_owned(),
            markdown: true,
        }
    } else {
        FieldText {
            text: value.to_owned(),
            markdown: false,
        }
    })
}

/// Field `field` of a c4-beta item that lists its markdown fields in `markdown`.
pub fn field_text_in(markdown: &[String], value: Option<&str>, field: &str) -> Option<FieldText> {
    let value = value?;
    Some(if markdown.iter().any(|f| f == field) {
        FieldText {
            text: value
                .get(1..value.len().saturating_sub(1))
                .unwrap_or("")
                .to_owned(),
            markdown: true,
        }
    } else {
        FieldText {
            text: value.to_owned(),
            markdown: false,
        }
    })
}

/// `parts` as one line.
pub fn join_texts(parts: Vec<Part>) -> Text {
    Text::Line(parts)
}

/// Fixed words that are no label (a type name, the legend's heading): never markdown.
pub fn fixed_text(text: &str) -> Text {
    Text::Line(vec![Part::Fixed(text.to_owned())])
}

/// What markdown reads that plain text does not: emphasis, code spans and backslash escapes.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '*' => out.push_str("&#42;"),
            '_' => out.push_str("&#95;"),
            '`' => out.push_str("&#96;"),
            '\\' => out.push_str("&#92;"),
            c => out.push(c),
        }
    }
    out
}

/// `t` as the label layout takes it: each field read by `read` (core's handler, which gives the
/// render its warnings), the fixed words as written; markdown when a field is, the parts that
/// are not then escaped.
pub fn read_text(t: &Text, mut read: impl FnMut(&FieldText) -> LabelSource) -> LabelSource {
    enum Read<'a> {
        Fixed(&'a str),
        Field(LabelSource),
    }
    let sources: Vec<Read<'_>> = match t {
        Text::One(f) => vec![Read::Field(read(f))],
        Text::Line(parts) => parts
            .iter()
            .map(|p| match p {
                Part::Fixed(s) => Read::Fixed(s),
                Part::Field(f) => Read::Field(read(f)),
            })
            .collect(),
    };
    let markdown = sources
        .iter()
        .any(|s| matches!(s, Read::Field(s) if s.markup == Markup::Markdown));
    let mut text = String::new();
    for s in &sources {
        match s {
            Read::Fixed(s) if markdown => text.push_str(&escaped(s)),
            Read::Fixed(s) => text.push_str(s),
            Read::Field(s) if markdown && s.markup != Markup::Markdown => {
                text.push_str(&escaped(&s.text));
            }
            Read::Field(s) => text.push_str(&s.text),
        }
    }
    LabelSource {
        text,
        markup: if markdown {
            Markup::Markdown
        } else {
            Markup::Plain
        },
    }
}
