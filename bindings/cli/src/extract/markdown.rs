//! Mermaid blocks in Markdown: backtick and tilde fences whose info string is `mermaid` (or
//! MyST and Quarto's `{mermaid}`), and colon fences (`::: mermaid` in Azure DevOps wikis,
//! `:::{mermaid}` in MyST), also inside block quotes and list items.
//!
//! A fence follows CommonMark: three or more backticks or tildes (colons for colon fences),
//! closed by a run of the same character at least as long with nothing else on the line; an
//! unclosed fence runs to the end of the file, or of its block quote. Fences of other
//! languages are skipped whole, so a diagram shown inside a ```` ```markdown ```` example is
//! not checked. HTML comments `<!-- naiad: off -->`, `<!-- naiad: on -->` and
//! `<!-- naiad: ignore -->` (the next block only) switch checking.

use super::{Block, Builder, Line, Switches, indent_of, lines, switch};

/// Bytes of `text`'s first `depth` block quote markers (each up to three spaces, `>` and one
/// optional space), or `None` when it has fewer.
fn strip_quotes(text: &str, depth: usize) -> Option<usize> {
    let mut at = 0;
    for _ in 0..depth {
        let rest = &text[at..];
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        if spaces > 3 || !rest[spaces..].starts_with('>') {
            return None;
        }
        at += spaces + 1;
        if text[at..].starts_with(' ') {
            at += 1;
        }
    }
    Some(at)
}

/// How many block quote markers open `text`.
fn quote_depth(text: &str) -> usize {
    let mut depth = 0;
    while strip_quotes(text, depth + 1).is_some() {
        depth += 1;
    }
    depth
}

/// An opening fence.
struct Fence {
    /// `` ` ``, `~` or `:`.
    char: u8,
    /// Length of its run.
    len: usize,
    /// Indentation before it, after the quote markers.
    indent: usize,
    /// Whether its info string names Mermaid.
    mermaid: bool,
    /// Whether the info string was `{mermaid}` (MyST, Quarto): option lines may follow.
    braced: bool,
}

/// The fence `rest` (a line after its quote markers) opens, if any.
fn fence(rest: &str) -> Option<Fence> {
    let indent = indent_of(rest);
    let r = &rest[indent..];
    let char = *r.as_bytes().first()?;
    if !matches!(char, b'`' | b'~' | b':') {
        return None;
    }
    let len = r.bytes().take_while(|&b| b == char).count();
    if len < 3 {
        return None;
    }
    let info = r[len..].trim();
    if char == b'`' && info.contains('`') {
        return None;
    }
    let word = info.split_whitespace().next().unwrap_or("");
    let braced = word.starts_with('{');
    let lang = word.trim_start_matches('{').trim_end_matches('}');
    let lang = lang.split(['{', ',']).next().unwrap_or(lang);
    Some(Fence {
        char,
        len,
        indent,
        mermaid: lang.eq_ignore_ascii_case("mermaid"),
        braced,
    })
}

/// Whether `rest` closes `open`.
fn closes(rest: &str, open: &Fence) -> bool {
    let r = rest.trim_start_matches([' ', '\t']);
    let run = r.bytes().take_while(|&b| b == open.char).count();
    run >= open.len && r[run..].trim().is_empty()
}

/// Whether `text` is a MyST directive option line (`:caption: Flow`).
fn is_option_line(text: &str) -> bool {
    let Some(rest) = text.trim_start().strip_prefix(':') else {
        return false;
    };
    rest.find(':').is_some_and(|end| {
        end > 0
            && rest[..end]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// The Mermaid blocks of a Markdown source.
pub(super) fn blocks(src: &str) -> Vec<Block> {
    let lines = lines(src);
    let mut out = Vec::new();
    let mut switches = Switches::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let text = line.text();
        let depth = quote_depth(text);
        let prefix = strip_quotes(text, depth).unwrap_or(0);
        let rest = &text[prefix..];
        i += 1;
        if let Some(comment) = rest
            .trim()
            .strip_prefix("<!--")
            .and_then(|c| c.strip_suffix("-->"))
        {
            if let Some(s) = switch(comment) {
                switches.apply(s);
            }
            continue;
        }
        let Some(open) = fence(rest) else {
            continue;
        };
        // A colon fence of another directive (`:::{note}`) holds Markdown: keep scanning it.
        if open.char == b':' && !open.mermaid {
            continue;
        }
        let mut builder = Builder::new(line);
        let mut body: Vec<(Line<'_>, usize)> = Vec::new();
        while i < lines.len() {
            let inner = lines[i];
            let Some(skip) = strip_quotes(inner.text(), depth) else {
                break; // The block quote ended.
            };
            i += 1;
            let rest = &inner.text()[skip..];
            if closes(rest, &open) {
                break;
            }
            let spaces = indent_of(rest).min(open.indent);
            body.push((inner, skip + spaces));
        }
        if !open.mermaid || !switches.take() {
            continue;
        }
        let mut from = 0;
        if open.braced {
            let content = |k: usize| {
                let (l, skip): (Line<'_>, usize) = body[k];
                &l.text()[skip.min(l.text().len())..]
            };
            if !body.is_empty() && content(0).trim() == "---" {
                if let Some(end) = (1..body.len()).find(|&k| content(k).trim() == "---") {
                    from = end + 1;
                }
            } else {
                while from < body.len() && is_option_line(content(from)) {
                    from += 1;
                }
            }
        }
        for &(l, skip) in &body[from..] {
            builder.push(l, skip);
        }
        out.push(builder.finish());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Format, blocks as find};

    fn texts(src: &str) -> Vec<String> {
        find(src, Format::Markdown)
            .into_iter()
            .map(|b| b.text)
            .collect()
    }

    #[test]
    fn finds_backtick_and_tilde_fences() {
        let src = "# Title\n\n```mermaid\npie\n```\n\ntext\n\n~~~~ Mermaid\ngraph TD\n~~~\n~~~~\n";
        assert_eq!(texts(src), ["pie\n", "graph TD\n~~~\n"]);
    }

    #[test]
    fn skips_other_fences_whole() {
        let src = "````markdown\n```mermaid\npie\n```\n````\n```js\nx\n```\n";
        assert!(texts(src).is_empty());
    }

    #[test]
    fn strips_list_indentation_and_quotes() {
        let src = "- item\n\n  ```mermaid\n  pie\n    \"A\" : 1\n  ```\n\n> > ```mermaid\n> > pie\n> > ```\n";
        assert_eq!(texts(src), ["pie\n  \"A\" : 1\n", "pie\n"]);
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end() {
        assert_eq!(texts("```mermaid\npie\n\"A\" : 1"), ["pie\n\"A\" : 1"]);
        // ... or to the end of its block quote.
        assert_eq!(texts("> ```mermaid\n> pie\nafter\n"), ["pie\n"]);
    }

    #[test]
    fn reads_myst_and_quarto() {
        let src = "```{mermaid}\n:caption: Flow\n:align: center\n\ngraph TD\n```\n\
                   ```{mermaid}\n---\ncaption: x\n---\npie\n```\n\
                   ```{mermaid}\n%%| fig-width: 6\nflowchart LR\n```\n";
        assert_eq!(
            texts(src),
            ["\ngraph TD\n", "pie\n", "%%| fig-width: 6\nflowchart LR\n"]
        );
    }

    #[test]
    fn reads_colon_fences() {
        let src = "::: mermaid\npie\n:::\n\n:::{note}\n```mermaid\ngraph TD\n```\n:::\n\n::::{mermaid}\nflowchart LR\n::::\n";
        assert_eq!(texts(src), ["pie\n", "graph TD\n", "flowchart LR\n"]);
    }

    #[test]
    fn switches_turn_checking_off() {
        let src = "<!-- naiad: off -->\n```mermaid\na\n```\n<!-- naiad: on -->\n\
                   <!-- naiad: ignore -->\n```mermaid\nb\n```\n```mermaid\nc\n```\n";
        assert_eq!(texts(src), ["c\n"]);
    }

    #[test]
    fn keeps_crlf_line_ends_and_maps_them() {
        let src = "```mermaid\r\npie\r\n```\r\n";
        let b = &find(src, Format::Markdown)[0];
        assert_eq!(b.text, "pie\r\n");
        assert_eq!(b.to_host(0), src.find("pie").unwrap());
        assert_eq!(&src[b.opening.0..b.opening.1], "```mermaid");
    }
}
