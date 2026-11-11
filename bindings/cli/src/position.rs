//! Byte offsets to lines and columns, in the units each output needs.

/// The starts of a text's lines, to turn byte offsets into lines and columns.
pub(crate) struct LineIndex<'a> {
    text: &'a str,
    /// Byte offset of each line's first byte; the first entry is 0.
    starts: Vec<usize>,
}

/// A column unit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unit {
    /// Unicode scalar values (what people count, and what `human` output prints).
    Chars,
    /// UTF-16 code units (LSP's default).
    Utf16,
    /// Bytes (LSP's `utf-8` position encoding).
    Bytes,
}

/// A 0-based line and column.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Position {
    /// 0-based line.
    pub line: usize,
    /// 0-based column, in the unit asked for.
    pub column: usize,
}

impl<'a> LineIndex<'a> {
    /// Indexes `text`. A line ends after `\n`; a `\r` before it belongs to the line.
    pub fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Self { text, starts }
    }

    /// The position of byte `offset` (clamped into the text and back to a character
    /// boundary).
    pub fn position(&self, offset: usize, unit: Unit) -> Position {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.starts.partition_point(|&s| s <= offset) - 1;
        let before = &self.text[self.starts[line]..offset];
        let column = match unit {
            Unit::Chars => before.chars().count(),
            Unit::Utf16 => before.encode_utf16().count(),
            Unit::Bytes => before.len(),
        };
        Position { line, column }
    }

    /// The byte offset of a position, clamped to the end of its line (or of the text).
    pub fn offset(&self, position: Position, unit: Unit) -> usize {
        let Some(&start) = self.starts.get(position.line) else {
            return self.text.len();
        };
        let end = self
            .starts
            .get(position.line + 1)
            .map_or(self.text.len(), |&next| next - 1);
        let line = &self.text[start..end];
        let mut counted = 0;
        for (i, c) in line.char_indices() {
            if counted >= position.column {
                return start + i;
            }
            counted += match unit {
                Unit::Chars => 1,
                Unit::Utf16 => c.len_utf16(),
                Unit::Bytes => c.len_utf8(),
            };
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_columns_in_each_unit() {
        let index = LineIndex::new("ab\n😀x\n");
        let at_x = "ab\n😀".len();
        assert_eq!(
            index.position(at_x, Unit::Chars),
            Position { line: 1, column: 1 }
        );
        assert_eq!(index.position(at_x, Unit::Utf16).column, 2);
        assert_eq!(index.position(at_x, Unit::Bytes).column, 4);
        // Inside the emoji: back to its start.
        assert_eq!(index.position(at_x - 1, Unit::Chars).column, 0);
        // Past the end: the end.
        assert_eq!(
            index.position(999, Unit::Chars),
            Position { line: 2, column: 0 }
        );
    }

    #[test]
    fn offsets_round_trip() {
        let text = "ab\n😀x\nlast";
        let index = LineIndex::new(text);
        for unit in [Unit::Chars, Unit::Utf16, Unit::Bytes] {
            for (offset, _) in text.char_indices() {
                assert_eq!(index.offset(index.position(offset, unit), unit), offset);
            }
        }
        // A column past the line's end stops at the line's end.
        assert_eq!(
            index.offset(Position { line: 0, column: 9 }, Unit::Chars),
            2
        );
        assert_eq!(
            index.offset(Position { line: 9, column: 0 }, Unit::Chars),
            text.len()
        );
    }
}
