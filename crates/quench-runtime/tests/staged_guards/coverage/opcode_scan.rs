//! Opcode scans of the derivation-debt walk: opcode lists, decode arms and the files they cover.

use super::*;

/// Whether `file` (relative to `src`) is a source file the decode check reads: a non-test `.rs`
/// file outside the Wasm compiler.
pub(super) fn is_undecoding_scanned(file: &str) -> bool {
    file.ends_with(".rs") && !is_test_file(file) && !file.starts_with("staged/wasm_emit/")
}

/// Whether `code` names opcodes or opcode families (`Op::`, `Class::`).
pub(super) fn names_opcodes(code: &str) -> bool {
    code.contains("Op::") || code.contains("Class::")
}

/// Whether `code` decodes records or an opcode or class arm (`Op::X =>`, `Class::X |`).
pub(super) fn decodes_opcodes(code: &str) -> bool {
    code.contains(".op()")
        || code.contains("Op::$")
        || opcode_arm(code, "Op::")
        || opcode_arm(code, "Class::")
}

/// Whether `code` has an arm `prefix X =>` or `prefix X |`.
pub(super) fn opcode_arm(code: &str, prefix: &str) -> bool {
    code.match_indices(prefix).any(|(at, _)| {
        let rest = &code[at + prefix.len()..];
        let name_end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let after = rest[name_end..].trim_start();
        after.starts_with("=>") || after.starts_with('|')
    })
}

/// `code` without its line comments.
pub(super) fn without_line_comments(code: &str) -> String {
    code.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The opcodes the lists of `code` name: `== Op::X`, `!= Op::X`, and the alternatives of each `matches!`.
pub(super) fn list_opcodes(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for operator in ["==", "!="] {
        for (at, _) in code.match_indices(operator) {
            names.extend(opcode_after(&code[at + 2..]));
        }
    }
    for (at, _) in code.match_indices("matches!(") {
        names.extend(matches_opcodes(code, at));
    }
    names
}

/// The opcode a path names at the start of `rest` (`Op::X`, behind an optional `bytecode::`).
pub(super) fn opcode_after(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let rest = rest
        .strip_prefix("crate::bytecode::")
        .or_else(|| rest.strip_prefix("bytecode::"))
        .unwrap_or(rest);
    rest.strip_prefix("Op::")
        .map(|rest| rest.chars().take_while(|c| ident_char(*c)).collect())
}

/// The opcodes named by the patterns of the `matches!(` at `at` in `code`; none for a single-opcode alias.
pub(super) fn matches_opcodes(code: &str, at: usize) -> Vec<String> {
    let body = &code[at + 9..];
    let mut depth = 1usize;
    let end = body
        .char_indices()
        .find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
            None
        })
        .unwrap_or(body.len());
    let Some((_, patterns)) = body[..end].split_once(',') else {
        return Vec::new();
    };
    let patterns = patterns.split(" if ").next().unwrap();
    let alternatives: Vec<&str> = patterns.split('|').collect();
    // A single-opcode alias the selector test pins (`ALIAS_SELECTORS`) is a checked name of its row.
    if alternatives.len() == 1
        && (ALIAS_SELECTORS.contains(&enclosing_function(code, at))
            || CRATE_ALIAS_SELECTORS.contains(&enclosing_function(code, at)))
    {
        return Vec::new();
    }
    alternatives
        .into_iter()
        .filter_map(|alternative| opcode_after(alternative))
        .collect()
}
