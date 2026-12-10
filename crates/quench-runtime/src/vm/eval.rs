use super::*;
use crate::value::Value;

mod compiled_script_cache;
mod direct_eval_bindings;
mod embedding_evaluation;
mod global_script_evaluation;
mod native_entry_points;

pub(crate) mod eval_source;
mod owned_host;
mod private_names;

/// Whether source contains only ECMAScript whitespace and comments. This is a
/// useful fast path for eval's common comment-only inputs: parsing an empty
/// Script has no bindings, side effects, or completion value other than
/// `undefined`.
fn only_trivia(source: &str) -> bool {
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let next = match bytes[index] {
            b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ' => Some(index + 1),
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                trivia_line_comment_end(source, index + 2)
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => trivia_block_comment_end(bytes, index),
            _ => source[index..]
                .chars()
                .next()
                .filter(|&character| is_ecmascript_whitespace(character))
                .map(|character| index + character.len_utf8()),
        };
        let Some(next) = next else {
            return false;
        };
        index = next;
    }
    true
}

/// Skips a `//` comment body from `index` to its line terminator; `None` on invalid UTF-8 boundaries.
/// The bytes of a comment delimiter: `//`, `/*` or `*/`.
const COMMENT_DELIMITER_LENGTH: usize = 2;
/// The UTF-8 bytes that begin U+2028 and U+2029, which end a line comment as a line break does.
const LINE_SEPARATOR_PREFIX: [u8; 2] = [0xe2, 0x80];

fn trivia_line_comment_end(source: &str, mut index: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    while index < bytes.len() {
        if matches!(bytes[index], b'\n' | b'\r') {
            break;
        }
        if bytes[index..].starts_with(&LINE_SEPARATOR_PREFIX)
            && matches!(
                bytes.get(index + LINE_SEPARATOR_PREFIX.len()),
                Some(0xa8 | 0xa9)
            )
        {
            break;
        }
        let character = source[index..].chars().next()?;
        index += character.len_utf8();
    }
    Some(index)
}

/// Skips a `/* */` comment starting at `index`; `None` when it is unterminated.
fn trivia_block_comment_end(bytes: &[u8], index: usize) -> Option<usize> {
    let end = bytes[index + COMMENT_DELIMITER_LENGTH..]
        .windows(COMMENT_DELIMITER_LENGTH)
        .position(|window| window == b"*/")?;
    Some(index + end + COMMENT_DELIMITER_LENGTH + COMMENT_DELIMITER_LENGTH)
}

// ECMAScript WhiteSpace includes Unicode Space_Separator characters; Rust additionally
// treats NEL as whitespace.
fn is_ecmascript_whitespace(character: char) -> bool {
    character != '\u{0085}' && (character == '\u{feff}' || character.is_whitespace())
}

/// Node accepts a small set of V8 optimization directives in eval strings
/// when `--allow-natives-syntax` is enabled. Quench does not expose V8's
/// optimizing compiler, but these directives can still be represented as
/// `void(argument)` so their argument expressions retain their normal
/// evaluation and the residual compiler can parse the surrounding code.
/// Keep the replacement the same byte length to preserve source locations.
fn strip_v8_optimization_intrinsics(source: &str) -> std::borrow::Cow<'_, str> {
    if !V8_OPTIMIZATION_DIRECTIVES
        .iter()
        .any(|directive| source.contains(directive))
    {
        return std::borrow::Cow::Borrowed(source);
    }
    std::borrow::Cow::Owned(replace_v8_directive_calls(source))
}

const V8_OPTIMIZATION_DIRECTIVES: [&str; 2] = [
    "%PrepareFunctionForOptimization",
    "%OptimizeFunctionOnNextCall",
];
const VOID_KEYWORD: &str = "void";

/// Rewrites every directive that is followed by a call's `(`, scanning code
/// outside string literals and comments.
fn replace_v8_directive_calls(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = source.to_owned();
    let mut index = 0;
    while index < bytes.len() {
        index = match skip_literal_or_comment(bytes, index) {
            Some(next) => next,
            None => rewrite_directive_at(bytes, index, &mut output),
        };
    }
    output
}

/// The index after the string literal or comment starting at `index`, if one starts there.
fn skip_literal_or_comment(bytes: &[u8], index: usize) -> Option<usize> {
    match bytes[index] {
        quote @ (b'\'' | b'"' | b'`') => Some(skip_quoted(bytes, index, quote)),
        _ if bytes[index..].starts_with(b"//") => Some(skip_line_comment(bytes, index)),
        _ if bytes[index..].starts_with(b"/*") => Some(skip_block_comment(bytes, index)),
        _ => None,
    }
}

/// A backslash escape consumes the backslash and the byte it escapes.
const BACKSLASH_ESCAPE_LEN: usize = 2;

fn skip_quoted(bytes: &[u8], index: usize, delimiter: u8) -> usize {
    let mut next = index + 1;
    while next < bytes.len() {
        if bytes[next] == b'\\' {
            next = (next + BACKSLASH_ESCAPE_LEN).min(bytes.len());
        } else {
            next += 1;
            if bytes[next - 1] == delimiter {
                break;
            }
        }
    }
    next
}

fn skip_line_comment(bytes: &[u8], index: usize) -> usize {
    let mut next = index + b"//".len();
    while next < bytes.len() && bytes[next] != b'\n' {
        next += 1;
    }
    next
}

fn skip_block_comment(bytes: &[u8], index: usize) -> usize {
    let mut next = index + b"/*".len();
    while next + 1 < bytes.len() && !bytes[next..].starts_with(b"*/") {
        next += 1;
    }
    (next + b"*/".len()).min(bytes.len())
}

/// Replaces a directive starting at `index` when it is a call; returns the index to scan from next.
fn rewrite_directive_at(bytes: &[u8], index: usize, output: &mut String) -> usize {
    let Some(directive) = V8_OPTIMIZATION_DIRECTIVES
        .iter()
        .find(|directive| bytes[index..].starts_with(directive.as_bytes()))
    else {
        return index + 1;
    };
    let end = index + directive.len();
    if followed_by_open_paren(bytes, end) {
        output.replace_range(index..end, &void_replacement(directive));
    }
    end
}

fn followed_by_open_paren(bytes: &[u8], end: usize) -> bool {
    let mut next = end;
    while next < bytes.len() && bytes[next].is_ascii_whitespace() {
        next += 1;
    }
    next < bytes.len() && bytes[next] == b'('
}

fn void_replacement(directive: &str) -> String {
    format!(
        "{VOID_KEYWORD}{}",
        " ".repeat(directive.len() - VOID_KEYWORD.len())
    )
}

/// A compilation's scratch phase (`prepare_embedding_specialized_script_retaining`): while it
/// lives the thread's large blocks come from the scratch arena (`quench_alloc::adopt_scratch_thread`),
/// and when it ends the arena's free pages go back (`quench_alloc::release_scratch_phase`).
struct ScratchPhase;

impl ScratchPhase {
    fn begin() -> Self {
        quench_alloc::adopt_scratch_thread();
        Self
    }
}

impl Drop for ScratchPhase {
    fn drop(&mut self) {
        quench_alloc::leave_scratch_thread();
        quench_alloc::release_scratch_phase();
    }
}

#[cfg(test)]
mod tests {
    use super::only_trivia;

    #[test]
    fn trivia_scanner_accepts_ecmascript_unicode_space_and_rejects_other_text() {
        assert!(only_trivia(
            "\u{FEFF}\u{2003}/* comment */\u{2028}// line comment"
        ));
        assert!(!only_trivia("\u{0085}"));
        assert!(!only_trivia("/* unterminated"));
        assert!(!only_trivia("1"));
    }
}
