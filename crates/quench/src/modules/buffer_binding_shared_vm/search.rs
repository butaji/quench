//! The searches of `internalBinding('buffer')` (node_buffer.cc `IndexOfString`,
//! `IndexOfBuffer` and `IndexOfNumber`): Node's offset clamping and the byte search.
use super::*;

/// `IndexOfOffset`: the search start inside the buffer, or `None` for no possible match.
pub(super) fn index_of_offset(
    length: usize,
    offset: i64,
    needle: usize,
    forward: bool,
) -> Option<usize> {
    let length = length as i64;
    let needle = needle as i64;
    let start = if offset < 0 {
        if offset + length >= 0 {
            length + offset
        } else if forward || needle == 0 {
            0
        } else {
            return None;
        }
    } else if offset.saturating_add(needle) <= length {
        offset
    } else if needle == 0 {
        length
    } else if forward {
        return None;
    } else {
        length - 1
    };
    Some(start as usize)
}

/// `nbytes::SearchString` over `width`-byte units: the byte position of the first match
/// at or after `start`, or of the last at or before it.
fn search(
    haystack: &[u8],
    needle: &[u8],
    start: usize,
    forward: bool,
    width: usize,
) -> Option<usize> {
    let units = haystack.len() / width;
    let needle_units = needle.len() / width;
    let last = units.checked_sub(needle_units)?;
    let start = start / width;
    let needle = &needle[..needle_units * width];
    if width == 1 {
        return if forward {
            let from = haystack.get(start..)?;
            memchr::memmem::find(from, needle).map(|position| position + start)
        } else {
            memchr::memmem::rfind(&haystack[..start.min(last) + needle.len()], needle)
        };
    }
    let matches = |unit: &usize| haystack[unit * width..unit * width + needle.len()] == *needle;
    let found = if forward {
        (start..=last).find(matches)
    } else {
        (0..=start.min(last)).rev().find(matches)
    };
    found.map(|unit| unit * width)
}

/// How node_buffer.cc's two searches treat UCS-2 alignment, which they do differently.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Needle {
    /// `IndexOfString`: the haystack is cut to whole code units and a forward search
    /// starts at the next unit boundary.
    String,
    /// `IndexOfBuffer`: only the search end is cut to whole units.
    Buffer,
}

/// The first byte a search may start at, or `None` when no match can start in range.
fn search_start(
    start: Option<usize>,
    length: usize,
    search_end: usize,
    forward: bool,
    width: usize,
    kind: Needle,
) -> Option<usize> {
    let mut start = start.filter(|_| length > 0)?;
    if start >= search_end {
        if forward || search_end == 0 {
            return None;
        }
        start = search_end - 1;
    }
    if kind == Needle::String && width == UCS2_WIDTH && forward {
        start += start % UCS2_WIDTH;
        if start >= search_end {
            return None;
        }
    }
    Some(start)
}

/// `IndexOfString` and `IndexOfBuffer` after the needle is encoded: Node's clamping of the
/// start and `end` around `search`.
pub(super) fn index_of(
    haystack: &[u8],
    needle: &[u8],
    offset: i64,
    end: i64,
    forward: bool,
    width: usize,
    kind: Needle,
) -> f64 {
    let length = if kind == Needle::String {
        haystack.len() / width * width
    } else {
        haystack.len()
    };
    let search_end = (end.max(0) as usize).min(length) / width * width;
    let start = index_of_offset(length, offset, needle.len(), forward);
    if needle.is_empty() {
        return start.map_or(-1.0, |start| start.min(search_end) as f64);
    }
    let Some(start) = search_start(start, length, search_end, forward, width, kind) else {
        return -1.0;
    };
    if (forward && needle.len() + start > search_end)
        || needle.len() > search_end
        || needle.len() < width
    {
        return -1.0;
    }
    search(&haystack[..search_end], needle, start, forward, width)
        .map_or(-1.0, |position| position as f64)
}

/// The width of the units an `encodingsMap` encoding searches by.
pub(super) fn search_width(encoding: &str) -> usize {
    if encoding == "utf16le" {
        UCS2_WIDTH
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_of_follows_node_clamping() {
        let haystack = b"abcabc";
        assert_eq!(
            index_of(haystack, b"bc", 0, 6, true, 1, Needle::String),
            1.0
        );
        assert_eq!(
            index_of(haystack, b"bc", 2, 6, true, 1, Needle::String),
            4.0
        );
        assert_eq!(
            index_of(haystack, b"bc", -1, 6, false, 1, Needle::String),
            4.0
        );
        assert_eq!(
            index_of(haystack, b"bc", 3, 6, false, 1, Needle::String),
            1.0
        );
        assert_eq!(
            index_of(haystack, b"bc", 0, 4, true, 1, Needle::String),
            1.0
        );
        assert_eq!(
            index_of(haystack, b"bc", 2, 5, true, 1, Needle::String),
            -1.0
        );
        assert_eq!(index_of(haystack, b"", 10, 6, true, 1, Needle::String), 6.0);
        assert_eq!(
            index_of(b"a\0b\0a\0", b"a\0", 1, 6, true, UCS2_WIDTH, Needle::String),
            4.0
        );
        assert_eq!(
            index_of(b"a\0b\0a\0", b"a\0", 1, 6, true, UCS2_WIDTH, Needle::Buffer),
            0.0
        );
    }
}
