//! Mermaid blocks in reStructuredText: the `.. mermaid::` directive of
//! `sphinxcontrib-mermaid` (its options skipped, its indented body checked, or the file its
//! argument names), and `.. code-block:: mermaid`, `.. code:: mermaid` and
//! `.. sourcecode:: mermaid`.
//!
//! A directive's body is the lines after it that are blank or indented deeper than the
//! directive, dedented by the smallest indentation among them. The comments
//! `.. naiad: off`, `.. naiad: on` and `.. naiad: ignore` (the next block only) switch
//! checking.

use super::{Block, Builder, Switches, indent_of, lines, switch};

/// What a directive line opens.
enum Directive<'a> {
    /// A Mermaid block, with the directive's argument (a file name for `.. mermaid::`).
    Mermaid(&'a str),
    /// Another directive.
    Other,
}

/// The directive `text` (a line without its indentation) opens, if any.
fn directive(text: &str) -> Option<Directive<'_>> {
    let rest = text.strip_prefix("..")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    let (name, arg) = rest.split_once("::")?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.'))
    {
        return None;
    }
    let arg = arg.trim();
    // Sphinx domains prefix names (`.. sphinx:mermaid::` is not a thing, but `rst:` is).
    let name = name.rsplit(':').next().unwrap_or(name);
    Some(match name {
        "mermaid" => Directive::Mermaid(arg),
        "code-block" | "code" | "sourcecode" if arg.eq_ignore_ascii_case("mermaid") => {
            Directive::Mermaid("")
        }
        _ => Directive::Other,
    })
}

/// Whether `text` (without indentation) is a field list item, a directive option
/// (`:caption: Flow`, `:zoom:`).
fn is_option(text: &str) -> bool {
    text.strip_prefix(':')
        .and_then(|r| r.find(':'))
        .is_some_and(|end| end > 0)
}

/// The Mermaid blocks of a reStructuredText source.
pub(super) fn blocks(src: &str) -> Vec<Block> {
    let lines = lines(src);
    let mut out = Vec::new();
    let mut switches = Switches::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let indent = indent_of(line.text());
        let rest = &line.text()[indent..];
        let Some(directive) = directive(rest) else {
            if let Some(s) = rest.strip_prefix("..").and_then(switch) {
                switches.apply(s);
            }
            continue;
        };
        let Directive::Mermaid(arg) = directive else {
            continue;
        };
        // The body: blank lines and lines indented deeper than the directive.
        let start = i;
        while i < lines.len() && (lines[i].is_blank() || indent_of(lines[i].text()) > indent) {
            i += 1;
        }
        let mut body = &lines[start..i];
        while body.last().is_some_and(|l| l.is_blank()) {
            body = &body[..body.len() - 1];
        }
        // Options come first, then a blank line, then the content.
        let mut from = 0;
        while from < body.len() && is_option(body[from].text().trim_start()) {
            from += 1;
        }
        while from < body.len() && body[from].is_blank() {
            from += 1;
        }
        let content = &body[from..];
        if !switches.take() {
            continue;
        }
        let mut builder = Builder::new(line);
        if content.is_empty() {
            if arg.is_empty() {
                continue; // Nothing to check.
            }
            let mut block = builder.finish();
            block.file = Some(arg.to_owned());
            out.push(block);
            continue;
        }
        let dedent = content
            .iter()
            .filter(|l| !l.is_blank())
            .map(|l| indent_of(l.text()))
            .min()
            .unwrap_or(0);
        for &l in content {
            builder.push(l, dedent);
        }
        out.push(builder.finish());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Format, blocks as find};

    #[test]
    fn reads_the_mermaid_directive() {
        let src = "Title\n=====\n\n.. mermaid::\n   :caption: A flow\n   :align: center\n\n   graph TD\n     A --> B\n\nAfter.\n";
        let blocks = find(src, Format::Rst);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "graph TD\n  A --> B\n");
        let at = blocks[0].text.find('A').unwrap();
        assert_eq!(&src[blocks[0].to_host(at)..][..7], "A --> B");
        assert_eq!(
            &src[blocks[0].opening.0..blocks[0].opening.1],
            ".. mermaid::"
        );
    }

    #[test]
    fn reads_code_blocks_and_file_arguments() {
        let src = ".. code-block:: mermaid\n\n    pie\n\n.. code:: python\n\n    x = 1\n\n.. mermaid:: diagrams/flow.mmd\n   :zoom:\n\n- item\n\n  .. mermaid::\n\n     pie\n";
        let blocks = find(src, Format::Rst);
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].text, "pie\n");
        assert_eq!(blocks[1].file.as_deref(), Some("diagrams/flow.mmd"));
        assert_eq!(blocks[2].text, "pie\n");
    }

    #[test]
    fn switches_turn_checking_off() {
        let src = ".. naiad: ignore\n\n.. mermaid::\n\n   a\n\n.. mermaid::\n\n   b\n";
        let blocks = find(src, Format::Rst);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "b\n");
    }
}
