// Ported from mermaid 12.3.0, `src/diagrams/treeView/boxDrawingPreprocessor.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12 also reads trees drawn with box-drawing characters (`├── src/`, `│   └── a.rs`, as
//! `tree` prints them): before parsing, each such line becomes the name indented by four
//! spaces per level, and lines of only `│` are dropped.

use naiad_core::preprocess::{is_space, js_trim};

const INDENT_UNIT: usize = 4;

fn branch(c: char) -> bool {
    matches!(c, '└' | '┗' | '├' | '┣')
}

fn dash(c: char) -> bool {
    matches!(c, '─' | '━')
}

fn box_char(c: char) -> bool {
    branch(c) || dash(c) || matches!(c, '│' | '┃')
}

/// `^[\s│┃]+$`.
fn decoration_only(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| is_space(c) || matches!(c, '│' | '┃'))
}

/// `^\s*%%`.
fn comment_line(line: &str) -> bool {
    line.trim_start_matches(is_space).starts_with("%%")
}

/// `^\s*(title[\t ]|accTitle[\t ]*:|accDescr[\t ]*[:{])`.
fn metadata_line(line: &str) -> bool {
    let t = line.trim_start_matches(is_space);
    if let Some(r) = t.strip_prefix("title") {
        return r.starts_with([' ', '\t']);
    }
    if let Some(r) = t.strip_prefix("accTitle") {
        return r.trim_start_matches([' ', '\t']).starts_with(':');
    }
    if let Some(r) = t.strip_prefix("accDescr") {
        return r.trim_start_matches([' ', '\t']).starts_with([':', '{']);
    }
    false
}

/// A line with tabs as four spaces: each character with its byte in the original text and
/// its UTF-16 length.
fn normalize(line: &str, at: usize) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(line.len());
    for (i, c) in line.char_indices() {
        if c == '\t' {
            out.extend(std::iter::repeat_n((' ', at + i), 4));
        } else {
            out.push((c, at + i));
        }
    }
    out
}

/// The UTF-16 index of the first branch character.
fn branch_column(chars: &[(char, usize)]) -> Option<(usize, usize)> {
    let mut col = 0;
    for (k, &(c, _)) in chars.iter().enumerate() {
        if branch(c) {
            return Some((k, col));
        }
        col += c.len_utf16();
    }
    None
}

/// A problem v12's preprocessor throws: the message and the byte span in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxError {
    /// `TREEVIEW_EMPTY_NODE` or `TREEVIEW_INDENTATION`.
    pub code: &'static str,
    /// v12's message.
    pub message: String,
    /// Where, in bytes of the input.
    pub span: (usize, usize),
}

/// The text after v12's preprocessing, with the byte of the input each byte comes from.
#[derive(Debug)]
pub struct Preprocessed {
    /// The text the parser reads.
    pub text: String,
    /// For each byte of `text`, the input byte it comes from (one past for the end).
    pub origin: Vec<usize>,
}

impl Preprocessed {
    fn identity(input: &str) -> Self {
        Self {
            text: input.to_owned(),
            origin: (0..=input.len()).collect(),
        }
    }

    fn push(&mut self, s: &str, at: usize) {
        self.text.push_str(s);
        self.origin.extend(std::iter::repeat_n(at, s.len()));
    }

    fn push_mapped(&mut self, chars: &[(char, usize)]) {
        for &(c, at) in chars {
            let mut b = [0; 4];
            self.push(c.encode_utf8(&mut b), at);
        }
    }
}

/// `preprocessBoxDrawing`: unchanged unless a line after the `treeView-beta` line holds a
/// box-drawing character.
///
/// # Errors
///
/// A box-drawing line with nothing after its prefix, or an indented line without one.
pub fn preprocess_box_drawing(input: &str) -> Result<Preprocessed, BoxError> {
    // `input.split("\n")`, with each line's start.
    let mut lines = Vec::new();
    let mut at = 0;
    for line in input.split('\n') {
        lines.push((line, at));
        at += line.len() + 1;
    }
    let Some(keyword) = lines
        .iter()
        .position(|(l, _)| js_trim(l) == "treeView-beta")
    else {
        return Ok(Preprocessed::identity(input));
    };
    let content: Vec<Vec<(char, usize)>> = lines[keyword + 1..]
        .iter()
        .filter(|(l, _)| {
            !(js_trim(l).is_empty() || comment_line(l) || metadata_line(l) || decoration_only(l))
        })
        .map(|&(l, at)| normalize(l, at))
        .collect();
    if !content.iter().any(|l| l.iter().any(|&(c, _)| box_char(c))) {
        return Ok(Preprocessed::identity(input));
    }
    // `inferSegmentWidth`: the column of the first branch not at the start of its line.
    let segment = content
        .iter()
        .find_map(|l| branch_column(l).map(|(_, col)| col).filter(|&c| c > 0))
        .unwrap_or(INDENT_UNIT);
    let mut out = Preprocessed {
        text: String::with_capacity(input.len()),
        origin: Vec::with_capacity(input.len() + 1),
    };
    let mut first = true;
    let mut emit = |out: &mut Preprocessed, f: &mut dyn FnMut(&mut Preprocessed), at: usize| {
        if !first {
            out.push("\n", at.saturating_sub(1));
        }
        first = false;
        f(out);
    };
    for (n, &(line, at)) in lines.iter().enumerate() {
        let keep = |out: &mut Preprocessed| {
            let chars: Vec<(char, usize)> = line.char_indices().map(|(i, c)| (c, at + i)).collect();
            out.push_mapped(&chars);
        };
        if n <= keyword || js_trim(line).is_empty() || comment_line(line) || metadata_line(line) {
            emit(&mut out, &mut { keep }, at);
            continue;
        }
        if decoration_only(line) {
            continue;
        }
        let normalized = normalize(line, at);
        if let Some((k, col)) = branch_column(&normalized) {
            let depth = (col as f64 / segment as f64 + 0.5).floor() as usize + 1;
            let mut pos = k + 1;
            while pos < normalized.len() && dash(normalized[pos].0) {
                pos += 1;
            }
            while pos < normalized.len() && normalized[pos].0 == ' ' {
                pos += 1;
            }
            let mut end = normalized.len();
            while end > pos && is_space(normalized[end - 1].0) {
                end -= 1;
            }
            if end == pos {
                return Err(BoxError {
                    code: "TREEVIEW_EMPTY_NODE",
                    message: format!(
                        "Line {}: Empty node \u{2014} expected a filename or directory name after \
                         the box-drawing prefix",
                        n + 1
                    ),
                    span: (
                        normalized[k].1,
                        normalized[k].1 + normalized[k].0.len_utf8(),
                    ),
                });
            }
            let branch_at = normalized[k].1;
            let content = &normalized[pos..end];
            emit(
                &mut out,
                &mut |o: &mut Preprocessed| {
                    o.push(&" ".repeat(INDENT_UNIT * depth), branch_at);
                    o.push_mapped(content);
                },
                at,
            );
        } else if normalized
            .iter()
            .all(|&(c, _)| is_space(c) || box_char(c) && !branch(c))
        {
            continue;
        } else if normalized.iter().any(|&(c, _)| box_char(c)) {
            emit(&mut out, &mut { keep }, at);
        } else if normalized.first().is_some_and(|&(c, _)| is_space(c)) {
            return Err(BoxError {
                code: "TREEVIEW_INDENTATION",
                message: format!(
                    "Line {}: Unexpected indentation without box-drawing characters. In \
                     box-drawing format, use \u{251C}\u{2500}\u{2500} or \u{2514}\u{2500}\u{2500} \
                     prefixes for indented nodes.",
                    n + 1
                ),
                span: (at, at + line.len()),
            });
        } else {
            emit(&mut out, &mut { keep }, at);
        }
    }
    out.origin.push(input.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_box_drawing() {
        let src = "treeView-beta\n├── src/\n│   ├── a.rs\n│   └── b.rs\n│\n└── Cargo.toml\n";
        let p = preprocess_box_drawing(src).unwrap();
        assert_eq!(
            p.text,
            "treeView-beta\n    src/\n        a.rs\n        b.rs\n    Cargo.toml\n"
        );
        assert_eq!(p.origin.len(), p.text.len() + 1);
        let a = p.text.find("a.rs").unwrap();
        assert_eq!(&src[p.origin[a]..p.origin[a] + 4], "a.rs");
    }

    #[test]
    fn leaves_plain_trees() {
        let src = "treeView-beta\n  a\n";
        assert_eq!(preprocess_box_drawing(src).unwrap().text, src);
    }

    #[test]
    fn errors() {
        let e = preprocess_box_drawing("treeView-beta\n├──\n").unwrap_err();
        assert_eq!(e.code, "TREEVIEW_EMPTY_NODE");
        let e = preprocess_box_drawing("treeView-beta\n├── a\n  b\n").unwrap_err();
        assert_eq!(e.code, "TREEVIEW_INDENTATION");
    }
}
