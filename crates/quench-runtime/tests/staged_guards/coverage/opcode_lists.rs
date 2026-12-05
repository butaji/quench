//! The opcode lists of the staged layer outside its decode arms: `op == Op::X`, `op != Op::X` and
//! `matches!(op, Op::A | Op::B ..)`, each opcode such a list names counted as debt.

use super::aliases::{ALIAS_SELECTORS, CRATE_ALIAS_SELECTORS};
use super::scan::{code_lines, files_under, ident_at, ident_char, is_test_file};
use super::vocabulary::Vocabulary;
use super::*;
use std::path::Path;

/// Opcode lists in the staged layer outside its decode arms: `op == Op::X`, `op != Op::X` and
/// `matches!(op, Op::A | Op::B ..)`. A decode arm (`Op::X => ..`) gives an opcode its meaning once;
/// a list beside it is a second home of the same knowledge, so each opcode such a list names
/// counts (`list:X`), as a tier's would.
pub(super) fn count_staged_opcode_lists(
    root: &Path,
    words: &Vocabulary,
    debt: &mut DebtMap,
) {
    let mut files = vec!["staged.rs".to_owned()];
    files.extend(files_under(root, "staged"));
    for file in files {
        if !file.ends_with(".rs") || is_test_file(&file) {
            continue;
        }
        let code = code_lines(&std::fs::read_to_string(root.join(&file)).unwrap());
        for name in opcode_list_names(&code) {
            if words.opcodes.contains(name.as_str()) {
                *debt
                    .entry((file.clone(), format!("list:{name}")))
                    .or_insert(0) += 1;
            }
        }
    }
}

/// The opcodes the comparisons and `matches!` lists of `code` name, one entry per name.
fn opcode_list_names(code: &str) -> Vec<String> {
    let mut names = comparison_opcodes(code);
    names.extend(matches_opcodes(code));
    names
}

/// The opcodes that `op == Op::X` and `op != Op::X` name.
fn comparison_opcodes(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for operator in ["==", "!="] {
        for (at, _) in code.match_indices(operator) {
            names.extend(opcode_after(&code[at + operator.len()..]));
        }
    }
    names
}

/// The opcodes that `matches!(op, Op::A | Op::B ..)` lists name. A single-opcode alias's own
/// selector test (`ALIAS_SELECTORS`) is a checked name of its row, so it names no list.
fn matches_opcodes(code: &str) -> Vec<String> {
    const MATCHES_OPEN: &str = "matches!(";
    let mut names = Vec::new();
    for (at, _) in code.match_indices(MATCHES_OPEN) {
        let body = &code[at + MATCHES_OPEN.len()..];
        let Some((_, patterns)) = body[..matches_close(body)].split_once(',') else {
            continue;
        };
        let patterns = patterns.split(" if ").next().unwrap();
        let alternatives: Vec<&str> = patterns.split('|').collect();
        if alternatives.len() == 1 && is_alias_selector(enclosing_function(code, at)) {
            continue;
        }
        names.extend(alternatives.into_iter().filter_map(opcode_after));
    }
    names
}

/// The index of the `)` that closes the `matches!(` whose arguments `body` starts, or the length
/// of `body` when none does.
fn matches_close(body: &str) -> usize {
    let mut depth = 1usize;
    body.char_indices()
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
        .unwrap_or(body.len())
}

/// Whether `name` is a single-opcode alias that the selector tests pin.
fn is_alias_selector(name: &str) -> bool {
    ALIAS_SELECTORS.contains(&name) || CRATE_ALIAS_SELECTORS.contains(&name)
}

/// The opcode that `rest` starts with, when it starts with `Op::` (optionally path-qualified).
fn opcode_after(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let rest = rest
        .strip_prefix("crate::bytecode::")
        .or_else(|| rest.strip_prefix("bytecode::"))
        .unwrap_or(rest);
    rest.strip_prefix("Op::")
        .map(|rest| rest.chars().take_while(|c| ident_char(*c)).collect())
}

/// The name of the last function `code` opens before `at`: the function a position of a source falls in.
fn enclosing_function(code: &str, at: usize) -> &str {
    code[..at]
        .rmatch_indices("fn ")
        .find(|(start, _)| !code[..*start].ends_with(ident_char))
        .map_or("", |(start, _)| ident_at(code, start + 3))
}
