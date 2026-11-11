//! Finding Mermaid diagrams in documentation files: Markdown (with MyST, Quarto and colon
//! fences), reStructuredText (Sphinx), AsciiDoc and Org.
//!
//! Each format is a line scanner, not a full parser: it finds the blocks that hold a
//! diagram and copies their lines without the container's prefixes (indentation, `>` quote
//! markers), keeping for every line where it came from in the host file. That map turns a
//! diagnostic's range in the diagram back into a range in the host file.

mod asciidoc;
mod markdown;
mod org;
mod rst;

/// A document format that can hold diagrams.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// The whole file is one diagram (`.mmd`, `.mermaid`).
    Mermaid,
    /// Markdown: CommonMark, GFM, MDX, MyST, Quarto and R Markdown, colon fences.
    Markdown,
    /// reStructuredText and Sphinx.
    Rst,
    /// AsciiDoc (Asciidoctor Diagram, Antora).
    Asciidoc,
    /// Org mode.
    Org,
}

impl Format {
    /// Every format, for `--lang` and the config file.
    pub const ALL: [Format; 5] = [
        Format::Mermaid,
        Format::Markdown,
        Format::Rst,
        Format::Asciidoc,
        Format::Org,
    ];

    /// The name used on the command line and in the config file.
    pub fn name(self) -> &'static str {
        match self {
            Format::Mermaid => "mermaid",
            Format::Markdown => "markdown",
            Format::Rst => "rst",
            Format::Asciidoc => "asciidoc",
            Format::Org => "org",
        }
    }

    /// The format of a name, as [`Format::name`] gives it.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    /// The format a file extension (without the dot, any case) names, if any.
    pub fn of_extension(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "mmd" | "mermaid" => Format::Mermaid,
            "md" | "markdown" | "mdx" | "qmd" | "rmd" | "mkd" | "mdown" => Format::Markdown,
            "rst" | "rest" => Format::Rst,
            "adoc" | "asciidoc" | "asc" => Format::Asciidoc,
            "org" => Format::Org,
            _ => return None,
        })
    }

    /// The format an LSP language id names, if any.
    pub fn of_language_id(id: &str) -> Option<Self> {
        Some(match id {
            "mermaid" => Format::Mermaid,
            "markdown" | "mdx" | "quarto" | "rmd" | "myst" => Format::Markdown,
            "restructuredtext" | "rst" => Format::Rst,
            "asciidoc" => Format::Asciidoc,
            "org" => Format::Org,
            _ => return None,
        })
    }
}

/// A diagram found in a host file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The diagram source, without the host's prefixes.
    pub text: String,
    /// For each line of `text`, its start in `text` and in the host file, in order.
    lines: Vec<(usize, usize)>,
    /// The host file range of the line that opens the block (the fence, the directive), where
    /// problems that have no place in the diagram are reported.
    pub opening: (usize, usize),
    /// A diagram file the block names instead of holding the diagram (`.. mermaid:: a.mmd`,
    /// `mermaid::a.mmd[]`), as written, relative to the host file.
    pub file: Option<String>,
}

impl Block {
    /// The whole of `src` as one diagram.
    pub fn whole(src: &str) -> Self {
        let first_line = src.find('\n').unwrap_or(src.len());
        Block {
            text: src.to_owned(),
            lines: vec![(0, 0)],
            opening: (0, first_line),
            file: None,
        }
    }

    /// The host file offset of byte `offset` of [`Block::text`].
    pub fn to_host(&self, offset: usize) -> usize {
        let i = self
            .lines
            .partition_point(|&(text, _)| text <= offset)
            .saturating_sub(1);
        match self.lines.get(i) {
            Some(&(text, host)) => host + offset.saturating_sub(text),
            None => self.opening.0,
        }
    }

    /// The block offset of host offset `offset`, if the block holds it.
    pub fn to_text(&self, offset: usize) -> Option<usize> {
        let i = self
            .lines
            .partition_point(|&(_, host)| host <= offset)
            .checked_sub(1)?;
        let (text, host) = self.lines[i];
        let line_end = self
            .lines
            .get(i + 1)
            .map_or(self.text.len(), |&(next, _)| next);
        let at = text + (offset - host);
        (at <= line_end).then_some(at)
    }
}

/// The diagrams in `src`, read as `format`, in source order.
pub fn blocks(src: &str, format: Format) -> Vec<Block> {
    match format {
        Format::Mermaid => vec![Block::whole(src)],
        Format::Markdown => markdown::blocks(src),
        Format::Rst => rst::blocks(src),
        Format::Asciidoc => asciidoc::blocks(src),
        Format::Org => org::blocks(src),
    }
}

/// A line of a host file.
#[derive(Clone, Copy)]
struct Line<'a> {
    /// Byte offset of its first byte.
    start: usize,
    /// Its text with the line end (`\n`, `\r\n`).
    full: &'a str,
}

impl<'a> Line<'a> {
    /// The text without the line end.
    fn text(self) -> &'a str {
        self.full
            .strip_suffix('\n')
            .map_or(self.full, |t| t.strip_suffix('\r').unwrap_or(t))
    }

    /// Whether it holds only white space.
    fn is_blank(self) -> bool {
        self.text().trim().is_empty()
    }

    /// The host range of its text (for a block's `opening`).
    fn range(self) -> (usize, usize) {
        (self.start, self.start + self.text().len())
    }
}

/// The lines of `src`.
fn lines(src: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    for full in src.split_inclusive('\n') {
        out.push(Line { start, full });
        start += full.len();
    }
    out
}

/// Width of the leading spaces and tabs of `text` (a tab counts as one, as the formats that
/// need more forbid tabs in indentation anyway).
fn indent_of(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// Collects a block's lines.
struct Builder {
    block: Block,
}

impl Builder {
    fn new(opening: Line<'_>) -> Self {
        Builder {
            block: Block {
                text: String::new(),
                lines: Vec::new(),
                opening: opening.range(),
                file: None,
            },
        }
    }

    /// Adds `line` without its first `skip` bytes (clamped to a character boundary and to
    /// the line's text).
    fn push(&mut self, line: Line<'_>, skip: usize) {
        let mut skip = skip.min(line.text().len());
        while !line.full.is_char_boundary(skip) {
            skip -= 1;
        }
        self.block
            .lines
            .push((self.block.text.len(), line.start + skip));
        self.block.text.push_str(&line.full[skip..]);
    }

    fn finish(self) -> Block {
        self.block
    }
}

/// An inline switch that turns checking off and on, or skips the next block:
/// `naiad: off`, `naiad: on`, `naiad: ignore`, inside a comment the caller has unwrapped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Switch {
    Off,
    On,
    Ignore,
}

/// The switch a comment's text names (`naiad: off`, any spacing and case).
fn switch(comment: &str) -> Option<Switch> {
    let rest = comment.trim().strip_prefix("naiad")?.trim_start();
    let word = rest.strip_prefix(':')?.trim();
    match word.to_ascii_lowercase().as_str() {
        "off" => Some(Switch::Off),
        "on" => Some(Switch::On),
        "ignore" => Some(Switch::Ignore),
        _ => None,
    }
}

/// Applies switches as a scanner meets them.
#[derive(Default)]
struct Switches {
    off: bool,
    ignore_next: bool,
}

impl Switches {
    /// Notes a switch.
    fn apply(&mut self, s: Switch) {
        match s {
            Switch::Off => self.off = true,
            Switch::On => self.off = false,
            Switch::Ignore => self.ignore_next = true,
        }
    }

    /// Whether a block found now is checked; consumes a pending `ignore`.
    fn take(&mut self) -> bool {
        let ignored = std::mem::take(&mut self.ignore_next);
        !self.off && !ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_offsets_both_ways() {
        let src = "> ```mermaid\n> pie\n>   \"A\" : 1\n> ```\n";
        let blocks = blocks(src, Format::Markdown);
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!(b.text, "pie\n  \"A\" : 1\n");
        let a = b.text.find('A').unwrap();
        assert_eq!(&src[b.to_host(a)..b.to_host(a) + 1], "A");
        assert_eq!(b.to_text(b.to_host(a)), Some(a));
        assert_eq!(b.to_text(0), None);
    }

    #[test]
    fn extensions_pick_formats() {
        for (ext, f) in [
            ("MD", Format::Markdown),
            ("qmd", Format::Markdown),
            ("rst", Format::Rst),
            ("adoc", Format::Asciidoc),
            ("org", Format::Org),
            ("mmd", Format::Mermaid),
        ] {
            assert_eq!(Format::of_extension(ext), Some(f));
        }
        assert_eq!(Format::of_extension("txt"), None);
        for f in Format::ALL {
            assert_eq!(Format::from_name(f.name()), Some(f));
        }
    }

    #[test]
    fn reads_switches() {
        assert_eq!(switch(" naiad: off "), Some(Switch::Off));
        assert_eq!(switch("naiad:ON"), Some(Switch::On));
        assert_eq!(switch("naiad : ignore"), Some(Switch::Ignore));
        assert_eq!(switch("naiad off"), None);
        assert_eq!(switch("fmt: off"), None);
    }
}
