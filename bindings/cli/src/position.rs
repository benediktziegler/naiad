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
        };
        Position { line, column }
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
        // Inside the emoji: back to its start.
        assert_eq!(index.position(at_x - 1, Unit::Chars).column, 0);
        // Past the end: the end.
        assert_eq!(
            index.position(999, Unit::Chars),
            Position { line: 2, column: 0 }
        );
    }
}
