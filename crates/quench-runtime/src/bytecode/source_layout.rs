//! The source layout of a program: line starts and UTF-16 excess.

#[allow(unused_imports)]
use super::*;

/// The callee a failed call at a source byte offset names in its error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallSiteDescription {
    pub(crate) offset: u32,
    pub(crate) construct: bool,
    pub(crate) callee: String,
    /// Node's first-line expression, as a range in the admitted source snapshot.
    pub(crate) expression: Option<SourceSpan>,
}

/// A source text's line starts and UTF-16 excess table: what maps a byte offset of the text to
/// its line and column. Made once per text, on the first position that asks for one.
#[derive(Debug)]
pub(crate) struct SourceLayout {
    /// The byte offset of each line start (`source_line_starts`).
    pub(super) line_starts: Box<[u32]>,
    /// The byte offset of each non-ASCII character, with the running excess of its UTF-8 bytes
    /// over its UTF-16 units through it (`source_utf16_excess`).
    pub(super) utf16_excess: Box<[(usize, usize)]>,
}

impl SourceLayout {
    #[inline]
    pub(crate) fn of(text: &str) -> Self {
        Self {
            line_starts: source_line_starts(text)
                .map(|start| u32::try_from(start).unwrap_or(u32::MAX))
                .collect(),
            utf16_excess: source_utf16_excess(text).into(),
        }
    }

    /// The line and UTF-16 column of byte `offset` of the text: the line holding it, and its
    /// column counted in UTF-16 units from the line start.
    pub(crate) fn line_column(&self, offset: usize) -> SourcePosition {
        let starts = &self.line_starts;
        let line_index = starts
            .partition_point(|start| *start as usize <= offset)
            .saturating_sub(1);
        let line_start = starts[line_index] as usize;
        let excess_before = |offset: usize| {
            self.utf16_excess
                .partition_point(|(character, _)| *character < offset)
                .checked_sub(1)
                .map_or(0, |index| self.utf16_excess[index].1)
        };
        let column = offset - line_start - (excess_before(offset) - excess_before(line_start));
        SourcePosition {
            line: u32::try_from(line_index.saturating_add(1)).unwrap_or(u32::MAX),
            column: u32::try_from(column.saturating_add(1)).unwrap_or(u32::MAX),
        }
    }
}

/// Byte offset of each non-ASCII character of `text` with the running excess of UTF-8 bytes
/// over UTF-16 units through it.
pub(crate) fn source_utf16_excess(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut table = Vec::new();
    let mut excess = 0;
    let mut offset = 0;
    while let Some(skipped) = ascii_prefix_len(&bytes[offset..]) {
        offset += skipped;
        let character = text[offset..]
            .chars()
            .next()
            .expect("a non-ASCII byte starts a character");
        excess += character.len_utf8() - character.len_utf16();
        table.push((offset, excess));
        offset += character.len_utf8();
    }
    table
}

/// The bytes of `bytes` before its first non-ASCII byte, `None` when every one is ASCII:
/// a word of bytes at a time, as source text is nearly all ASCII.
pub(super) fn ascii_prefix_len(bytes: &[u8]) -> Option<usize> {
    const WORD: usize = size_of::<u64>();
    const HIGH_BITS: u64 = u64::from_ne_bytes([0x80; WORD]);
    let (words, _) = bytes.as_chunks::<WORD>();
    let mut offset = 0;
    for word in words {
        if u64::from_ne_bytes(*word) & HIGH_BITS != 0 {
            break;
        }
        offset += WORD;
    }
    bytes[offset..]
        .iter()
        .position(|byte| !byte.is_ascii())
        .map(|position| offset + position)
}
