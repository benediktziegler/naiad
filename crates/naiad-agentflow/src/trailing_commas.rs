// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/trailing-commas.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's `stripLineTrailingCommas`: a multi-line `@{ … }` body without the commas that end its
//! lines, for the one retry v12 made when the body failed as block YAML.

use naiad_core::preprocess::is_space;

struct Open {
    single: bool,
    double: bool,
    flow_depth: usize,
}

/// Scans `line`, updating `open`; returns where a `#` comment starts.
fn scan_line(line: &[char], open: &mut Open) -> Option<usize> {
    let mut i = 0;
    while i < line.len() {
        let ch = line[i];
        if open.double {
            if ch == '\\' {
                i += 1;
            } else if ch == '"' {
                open.double = false;
            }
        } else if open.single {
            if ch == '\'' {
                open.single = false;
            }
        } else if ch == '"' {
            open.double = true;
        } else if ch == '\'' {
            open.single = true;
        } else if ch == '#' && (i == 0 || line[i - 1] == ' ' || line[i - 1] == '\t') {
            return Some(i);
        } else if ch == '[' || ch == '{' {
            open.flow_depth += 1;
        } else if ch == ']' || ch == '}' {
            open.flow_depth = open.flow_depth.saturating_sub(1);
        }
        i += 1;
    }
    None
}

fn indent_of(line: &str) -> usize {
    line.encode_utf16().count() - line.trim_start_matches(is_space).encode_utf16().count()
}

/// `/:\s*[>|][\d+-]*\s*$/`.
fn opens_block_scalar(code: &str) -> bool {
    let t = code.trim_end_matches(is_space);
    let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
    let Some(t) = t.strip_suffix(['>', '|']) else {
        return false;
    };
    t.trim_end_matches(is_space).ends_with(':')
}

/// The body without the commas that end its lines.
pub fn strip_line_trailing_commas(body: &str) -> String {
    let mut open = Open {
        single: false,
        double: false,
        flow_depth: 0,
    };
    let mut block_indent: Option<usize> = None;
    let mut out: Vec<String> = Vec::new();
    for line in body.split('\n') {
        if let Some(b) = block_indent {
            let indent = indent_of(line);
            if line.trim_matches(is_space).is_empty() || indent > b {
                out.push(line.to_owned());
                continue;
            }
            block_indent = None;
        }
        let chars: Vec<char> = line.chars().collect();
        let comment = scan_line(&chars, &mut open);
        if open.single || open.double || open.flow_depth > 0 {
            out.push(line.to_owned());
            continue;
        }
        let (code, rest): (String, String) = match comment {
            Some(at) => (chars[..at].iter().collect(), chars[at..].iter().collect()),
            None => (line.to_owned(), String::new()),
        };
        if opens_block_scalar(&code) {
            block_indent = Some(indent_of(line));
            out.push(line.to_owned());
            continue;
        }
        // `,([\t ]*)$` → `$1`.
        let kept = code.trim_end_matches([' ', '\t']);
        let tail = &code[kept.len()..];
        let code = match kept.strip_suffix(',') {
            Some(k) => format!("{k}{tail}"),
            None => code.clone(),
        };
        out.push(code + &rest);
    }
    out.join("\n")
}
