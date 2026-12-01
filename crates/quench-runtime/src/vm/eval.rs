use super::object_descriptors::PropertyDescriptorRecord;
use super::*;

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
        match bytes[index] {
            b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ' => index += 1,
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index += 2;
                while index < bytes.len() {
                    if matches!(bytes[index], b'\n' | b'\r') {
                        break;
                    }
                    if bytes[index..].starts_with(&[0xe2, 0x80])
                        && matches!(bytes.get(index + 2), Some(0xa8 | 0xa9))
                    {
                        break;
                    }
                    let Some(character) = source[index..].chars().next() else {
                        return false;
                    };
                    index += character.len_utf8();
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                let Some(end) = bytes[index + 2..]
                    .windows(2)
                    .position(|window| window == b"*/")
                else {
                    return false;
                };
                index += end + 4;
            }
            _ => {
                let Some(character) = source[index..].chars().next() else {
                    return false;
                };
                // ECMAScript WhiteSpace includes Unicode Space_Separator
                // characters; Rust additionally treats NEL as whitespace.
                if character != '\u{0085}' && (character == '\u{feff}' || character.is_whitespace())
                {
                    index += character.len_utf8();
                } else {
                    return false;
                }
            }
        }
    }
    true
}

/// Node accepts a small set of V8 optimization directives in eval strings
/// when `--allow-natives-syntax` is enabled. Quench does not expose V8's
/// optimizing compiler, but these directives can still be represented as
/// `void(argument)` so their argument expressions retain their normal
/// evaluation and the residual compiler can parse the surrounding code.
/// Keep the replacement the same byte length to preserve source locations.
fn strip_v8_optimization_intrinsics(source: &str) -> std::borrow::Cow<'_, str> {
    const DIRECTIVES: [&str; 2] = [
        "%PrepareFunctionForOptimization",
        "%OptimizeFunctionOnNextCall",
    ];
    const REPLACEMENT_KEYWORD: &str = "void";
    if !DIRECTIVES
        .iter()
        .any(|directive| source.contains(directive))
    {
        return std::borrow::Cow::Borrowed(source);
    }
    let bytes = source.as_bytes();
    let mut output = source.to_owned();
    let mut index = 0;
    let mut quote = None;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(delimiter) = quote {
            if byte == b'\\' {
                index = (index + 2).min(bytes.len());
                continue;
            }
            if byte == delimiter {
                quote = None;
            }
            index += 1;
            continue;
        }
        if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
            index += 1;
            continue;
        }
        if bytes[index..].starts_with(b"//") {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if bytes[index..].starts_with(b"/*") {
            index += 2;
            while index + 1 < bytes.len() && !bytes[index..].starts_with(b"*/") {
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            continue;
        }

        let Some(directive) = DIRECTIVES
            .iter()
            .find(|directive| bytes[index..].starts_with(directive.as_bytes()))
        else {
            index += 1;
            continue;
        };
        let end = index + directive.len();
        let mut next = end;
        while next < bytes.len() && bytes[next].is_ascii_whitespace() {
            next += 1;
        }
        if next == bytes.len() || bytes[next] != b'(' {
            index = end;
            continue;
        }
        output.replace_range(
            index..end,
            &format!(
                "{REPLACEMENT_KEYWORD}{}",
                " ".repeat(directive.len() - REPLACEMENT_KEYWORD.len())
            ),
        );
        index = end;
    }
    std::borrow::Cow::Owned(output)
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
