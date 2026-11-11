//! Mermaid blocks in AsciiDoc (Asciidoctor Diagram, Antora): a block whose attribute list
//! starts with `mermaid` (`[mermaid]`, `[mermaid,flow,svg]`) or is `[source,mermaid]`, as a
//! delimited literal, listing or open block (`....`, `----`, `--`) or as a paragraph up to
//! the next blank line, and the block macro `mermaid::flow.mmd[]`, which names a file.
//!
//! Line comments `// naiad: off`, `// naiad: on` and `// naiad: ignore` (the next block only)
//! switch checking.

use super::{Block, Builder, Switches, lines, switch};

/// Whether `attrs` (the text inside `[...]`) marks a Mermaid block.
fn is_mermaid(attrs: &str) -> bool {
    let mut parts = attrs.split(',').map(str::trim);
    match parts.next() {
        Some(first) if first.eq_ignore_ascii_case("mermaid") => true,
        Some(first) if first.eq_ignore_ascii_case("source") => parts
            .next()
            .is_some_and(|l| l.eq_ignore_ascii_case("mermaid")),
        _ => false,
    }
}

/// Whether `text` is a block delimiter: four or more `.`, `-`, `=`, `*`, `_`, `+`, `/`, or
/// the open block's `--`.
fn is_delimiter(text: &str) -> bool {
    let t = text.trim_end();
    if t == "--" {
        return true;
    }
    let Some(&c) = t.as_bytes().first() else {
        return false;
    };
    matches!(c, b'.' | b'-' | b'=' | b'*' | b'_' | b'+' | b'/')
        && t.len() >= 4
        && t.bytes().all(|b| b == c)
}

/// The Mermaid blocks of an AsciiDoc source.
pub(super) fn blocks(src: &str) -> Vec<Block> {
    let lines = lines(src);
    let mut out = Vec::new();
    let mut switches = Switches::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let text = line.text().trim_end();
        i += 1;
        if let Some(comment) = text.strip_prefix("//")
            && !comment.starts_with('/')
        {
            if let Some(s) = switch(comment) {
                switches.apply(s);
            }
            continue;
        }
        // Skip delimited comment blocks (`////`) and other delimited blocks whole, so a
        // `[mermaid]` written inside a listing is not read.
        if is_delimiter(text) {
            while i < lines.len() && lines[i].text().trim_end() != text {
                i += 1;
            }
            i += 1;
            continue;
        }
        if let Some(rest) = text.strip_prefix("mermaid::")
            && let Some(open) = rest.find('[')
            && rest.ends_with(']')
        {
            if switches.take() && open > 0 {
                let mut block = Builder::new(line).finish();
                block.file = Some(rest[..open].to_owned());
                out.push(block);
            }
            continue;
        }
        let Some(attrs) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) else {
            continue;
        };
        if !is_mermaid(attrs) {
            continue;
        }
        // Block titles (`.Title`) and further attribute lines may sit between.
        while i < lines.len() && {
            let t = lines[i].text();
            (t.starts_with('.') && !t.starts_with("..")) || (t.starts_with('[') && t.ends_with(']'))
        } {
            i += 1;
        }
        let mut builder = Builder::new(line);
        if let Some(open) = lines.get(i).map(|l| l.text().trim_end())
            && is_delimiter(open)
        {
            i += 1;
            while i < lines.len() && lines[i].text().trim_end() != open {
                builder.push(lines[i], 0);
                i += 1;
            }
            i += 1;
        } else {
            while i < lines.len() && !lines[i].is_blank() {
                builder.push(lines[i], 0);
                i += 1;
            }
        }
        if switches.take() {
            out.push(builder.finish());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Format, blocks as find};

    #[test]
    fn reads_delimited_and_paragraph_blocks() {
        let src = "= Doc\n\n[mermaid,flow,svg]\n.A flow\n....\ngraph TD\n  A --> B\n....\n\n[source,mermaid]\n----\npie\n----\n\n[mermaid]\nflowchart LR\n  x --> y\n\nText.\n";
        let blocks = find(src, Format::Asciidoc);
        let texts: Vec<_> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "graph TD\n  A --> B\n",
                "pie\n",
                "flowchart LR\n  x --> y\n"
            ]
        );
        assert_eq!(
            &src[blocks[0].opening.0..blocks[0].opening.1],
            "[mermaid,flow,svg]"
        );
    }

    #[test]
    fn reads_the_block_macro_and_skips_listings() {
        let src = "mermaid::diagrams/flow.mmd[format=svg]\n\n----\n[mermaid]\nnot a diagram\n----\n\n// naiad: ignore\n[mermaid]\nskipped\n";
        let blocks = find(src, Format::Asciidoc);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].file.as_deref(), Some("diagrams/flow.mmd"));
    }
}
