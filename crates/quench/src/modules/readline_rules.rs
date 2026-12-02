//! Readline's line-ending rule (`/\r?\n|\r(?!\n)/`), one home for the engine's readline module
//! and the residual support object, which includes this file. It is `no_std` and allocation-free:
//! it scans a borrowed slice of code units (UTF-16 in the engine, bytes in a residual program,
//! where the line-feed and carriage-return bytes never occur inside a UTF-8 sequence) and returns
//! ranges.

/// The line feed and carriage return as bytes, for the residual support (`line_ending` over bytes).
pub(crate) const BYTE_LINE_FEED: u8 = b'\n';
pub(crate) const BYTE_CARRIAGE_RETURN: u8 = b'\r';

/// The ranges of the first line ending in `units` at or after `from`: `(start, next)`, where
/// the line's text ends at `start` and the next line begins at `next`.
pub(crate) fn line_ending<Unit: Copy + PartialEq>(
    units: &[Unit],
    from: usize,
    line_feed: Unit,
    carriage_return: Unit,
) -> Option<(usize, usize)> {
    let mut index = from;
    while index < units.len() {
        if units[index] == line_feed {
            return Some((index, index + 1));
        }
        if units[index] == carriage_return {
            let crlf = units.get(index + 1) == Some(&line_feed);
            return Some((index, index + 1 + usize::from(crlf)));
        }
        index += 1;
    }
    None
}
