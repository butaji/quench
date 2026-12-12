/// Hex digits in a `\xHH` escape.
pub(super) const HEX_ESCAPE_DIGITS: usize = 2;
/// Escape and group-opener widths in bytes: `\X`, `\cX`, `\p{`, `(?<=` and `(?=`.
pub(super) const ESCAPE_PREFIX_LENGTH: usize = 2;
/// Width of a control escape `\cX`.
pub(super) const CONTROL_ESCAPE_LENGTH: usize = 3;
/// Width of a braced escape's prefix `\p{`, `\P{` or `\q{`.
pub(super) const BRACED_ESCAPE_PREFIX_LENGTH: usize = 3;
/// The `(?<` that opens a named group or a lookbehind; a lookbehind's `=` or `!` follows it.
pub(super) const LOOKBEHIND_PREFIX_LENGTH: usize = 3;
/// Width of a lookbehind opener `(?<=` or `(?<!`.
pub(super) const LOOKBEHIND_OPEN_LENGTH: usize = LOOKBEHIND_PREFIX_LENGTH + 1;
/// The `(?` that opens a lookahead; its `=` or `!` follows it.
pub(super) const LOOKAHEAD_PREFIX_LENGTH: usize = 2;
/// Width of a lookahead opener `(?=` or `(?!`.
pub(super) const LOOKAHEAD_OPEN_LENGTH: usize = LOOKAHEAD_PREFIX_LENGTH + 1;
/// The two delimiters of a braced or delimited escape, opening and closing.
pub(super) const DELIMITER_PAIR_LENGTH: usize = 2;
/// The `\k<` that opens a named back-reference.
pub(super) const NAMED_REFERENCE_PREFIX_LENGTH: usize = ESCAPE_PREFIX_LENGTH + 1;
