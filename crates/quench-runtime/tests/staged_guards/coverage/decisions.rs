//! The opcode decisions a file makes outside its staged row, counted per (file, token) as the
//! derivation debt: each spelling of an opcode or family, each predicate, and each hand-written
//! lane or stencil handler.

use super::scan::{ident_at, ident_char};
use super::stencil_rows::{
    lane_handlers_staged, named_function_bodies, stencil_functions_staged,
    staged_stencil_functions, Reach,
};
use super::vocabulary::{vocabulary, Vocabulary};
use super::*;

/// Adds each opcode decision in `code` to `debt` under `file`.
pub(super) fn count_decisions(
    code: &str,
    file: &str,
    words: &Vocabulary,
    debt: &mut DebtMap,
) {
    for token in decision_tokens(code, file, words) {
        *debt.entry((file.to_owned(), token)).or_insert(0) += 1;
    }
}

/// The tokens of every opcode decision in `code`: a file's own spellings of opcodes, predicates
/// and families, its hand-written lane handlers, and, in a b-jit stencils rows file, its
/// hand-written rows.
fn decision_tokens(code: &str, file: &str, words: &Vocabulary) -> Vec<String> {
    let mut tokens = opcode_identity_tokens(code, words);
    tokens.extend(predicate_tokens(code, words));
    tokens.extend(family_tag_tokens(code, words));
    tokens.extend(lane_handler_tokens(code));
    if file.contains("quench-bjit/stencils/") && file.ends_with("_rows.rs") {
        tokens.extend(stencil_hand_tokens(code));
    }
    tokens
}

/// Opcode identities: `Op::X`, `index::X` and the file's own aliases of the index module.
fn opcode_identity_tokens(code: &str, words: &Vocabulary) -> Vec<String> {
    let mut paths = vec!["Op::".to_owned(), "index::".to_owned()];
    for (at, _) in code.match_indices("index as ") {
        paths.push(format!("{}::", ident_at(code, at + 9)));
    }
    let mut tokens = Vec::new();
    for path in &paths {
        for (at, _) in code.match_indices(path.as_str()) {
            if code[..at].ends_with(ident_char) {
                continue;
            }
            let name = ident_at(code, at + path.len());
            if words.opcodes.contains(name) {
                tokens.push(format!("op:{name}"));
            }
        }
    }
    tokens
}

/// Opcode predicates (`.is_get_field()`) that the vocabulary names.
fn predicate_tokens(code: &str, words: &Vocabulary) -> Vec<String> {
    let mut tokens = Vec::new();
    for (at, _) in code.match_indices(".is_") {
        let name = ident_at(code, at + 1);
        if words.predicates.contains(name) && code[at + 1 + name.len()..].starts_with('(') {
            tokens.push(format!("is:{name}"));
        }
    }
    tokens
}

/// Family tags (`Class::X`, `JsDenotation::X`, `Operation::X`, `Meaning::X`) that name a variant
/// of their enum.
fn family_tag_tokens(code: &str, words: &Vocabulary) -> Vec<String> {
    let mut tokens = Vec::new();
    for (tag, variants) in [
        ("Class::", &words.classes),
        ("JsDenotation::", &words.denotations),
        ("Operation::", &words.operations),
        ("Meaning::", &words.meanings),
    ] {
        for (at, _) in code.match_indices(tag) {
            if code[..at].ends_with(ident_char) {
                continue;
            }
            let name = ident_at(code, at + tag.len());
            if variants.contains(name) {
                tokens.push(format!("{}{name}", &tag[..tag.len() - 1]));
            }
        }
    }
    tokens
}

/// Hand-written lane handlers: a `fn lane_` a macro did not generate. A `#[test]` function is no
/// handler: it checks the lane, whatever its name. A handler that runs its staged step
/// (`step_*_of`), itself or through a function of its own file that calls it, is that step's
/// projection, as a stencil row is (rule (a)).
fn lane_handler_tokens(code: &str) -> Vec<String> {
    let bodies = named_function_bodies(code);
    let lane_staged = lane_handlers_staged(&bodies);
    let mut tokens = Vec::new();
    for (at, _) in code.match_indices("fn lane_") {
        let name = ident_at(code, at + 3);
        let staged = lane_staged
            .iter()
            .any(|(function, staged)| *function == name && *staged);
        if !code[..at].ends_with(ident_char) && !is_test_fn(code, at) && !staged {
            tokens.push("fn:lane_*".to_owned());
        }
    }
    tokens
}

/// Whether the `fn` at `at` in `code` is marked `#[test]` on the line above it.
fn is_test_fn(code: &str, at: usize) -> bool {
    code[..at]
        .trim_end()
        .rsplit('\n')
        .next()
        .is_some_and(|line| line.trim() == "#[test]")
}

/// Hand-written b-jit stencil rows: a function of a `stencils/*_rows.rs` file whose body runs no
/// staged step of its opcode: it neither names `staged::` nor calls a family step (`step_of`,
/// `step_local_of`, ...), one of the staged Wasm operators of `STAGED_WASM_STEPS` or one of the
/// regexp `Machine`'s rows of `STAGED_REGEXP_ROWS`. A call of a staged accessor or helper alone
/// (`object_record_at`, `string_length::..`) is a hand-written row built from staged parts, and
/// still counts. The stencils name rows by code numbers, not opcodes, so the terms above cannot
/// see them. A row may run its step through a function of its own file (a numeric row's `number`,
/// an add row's `add_row`): see `stencil_functions_staged`.
fn stencil_hand_tokens(code: &str) -> Vec<String> {
    stencil_functions_staged(code, staged_stencil_functions())
        .iter()
        .filter(|reach| **reach == Reach::Hand)
        .map(|_| "fn:stencil_hand".to_owned())
        .collect()
}

#[test]
fn opcode_and_family_names_count_per_file() {
    let words = vocabulary();
    let op = words.opcodes.iter().next().unwrap();
    let class = words.classes.iter().next().unwrap();
    let code = format!(
        "fn f() {{ a == Op::{op} || b == Op::{op} || c == Class::{class} || Op::COUNT == 0 || WordOp::{op} == d }}"
    );
    let mut debt = BTreeMap::new();
    count_decisions(&code, "tier.rs", &words, &mut debt);
    assert_eq!(
        debt.get(&("tier.rs".to_owned(), format!("op:{op}"))),
        Some(&2)
    );
    assert_eq!(
        debt.get(&("tier.rs".to_owned(), format!("Class:{class}"))),
        Some(&1)
    );
    assert_eq!(debt.len(), 2, "{debt:?}");
}
