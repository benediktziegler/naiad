//! Mermaid blocks in Org mode: `#+begin_src mermaid` to `#+end_src` (any case, any
//! indentation; `ob-mermaid`), dedented by the smallest indentation of their lines. The
//! comments `# naiad: off`, `# naiad: on` and `# naiad: ignore` (the next block only) switch
//! checking.

use super::{Block, Builder, Switches, indent_of, lines, switch};

/// The language of a `#+begin_src` line, if `text` (without indentation) is one.
fn begin_src(text: &str) -> Option<&str> {
    let head = text.get(..11)?;
    if !head.eq_ignore_ascii_case("#+begin_src") {
        return None;
    }
    let rest = &text[11..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some(rest.split_whitespace().next().unwrap_or(""))
}

fn is_end_src(text: &str) -> bool {
    text.trim_end()
        .get(..9)
        .is_some_and(|h| h.eq_ignore_ascii_case("#+end_src"))
}

/// The Mermaid blocks of an Org source.
pub(super) fn blocks(src: &str) -> Vec<Block> {
    let lines = lines(src);
    let mut out = Vec::new();
    let mut switches = Switches::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let rest = line.text().trim_start();
        if let Some(comment) = rest.strip_prefix("# ") {
            if let Some(s) = switch(comment) {
                switches.apply(s);
            }
            continue;
        }
        let Some(lang) = begin_src(rest) else {
            continue;
        };
        let start = i;
        while i < lines.len() && !is_end_src(lines[i].text().trim_start()) {
            i += 1;
        }
        let body = &lines[start..i];
        i += 1;
        if !lang.eq_ignore_ascii_case("mermaid") || !switches.take() {
            continue;
        }
        let dedent = body
            .iter()
            .filter(|l| !l.is_blank())
            .map(|l| indent_of(l.text()))
            .min()
            .unwrap_or(0);
        let mut builder = Builder::new(line);
        for &l in body {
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
    fn reads_source_blocks() {
        let src = "* Heading\n  #+BEGIN_SRC mermaid :file flow.svg\n    graph TD\n      A --> B\n  #+END_SRC\n#+begin_src python\nx\n#+end_src\n# naiad: ignore\n#+begin_src mermaid\npie\n#+end_src\n";
        let blocks = find(src, Format::Org);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "graph TD\n  A --> B\n");
    }
}
