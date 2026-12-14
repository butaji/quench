//! Identifier helpers of the coverage tests: the identifier characters and the identifier at a position.

/// Whether `c` can be part of a Rust identifier.
pub(super) fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The identifier that follows `at` in `code`.
pub(super) fn ident_at(code: &str, at: usize) -> &str {
    let end = code[at..]
        .find(|c: char| !ident_char(c))
        .map_or(code.len(), |n| at + n);
    &code[at..end]
}
