//! The meaning debt of the tree: each call of a routine that does an operation's meaning in plain Rust,
//! outside the staged rows, so no tier can specialize it. Held by the shrink-only ledger
//! `staged/meaning_debt.txt`; a routine leaves `MEANING_ROUTINES` once no call of it is left.

use super::derivation::{Ledger, debt_source_files, hold_ledger};
use super::scan::{ident_char, is_test_file, production_code, src_root};
use super::*;

/// The routines that answer an operation's meaning outside its row, by the operation they answer. A
/// host effect (a frame push, a nested run, a materialization, a collection) is no meaning and is not
/// listed.
const MEANING_ROUTINES: &[&str] = &[
    // The VM's answers to a row's call-outs: property reads and writes, operators, conversions.
    "call_out",
    "owner_step",
    // Calls the general loop makes before the record's row.
    "try_inline_user_call",
    "try_inline_call_apply",
    "try_inline_construct",
    // (A read that met a getter is no debt: the interpreter and the lane run the one getter row,
    // `staged::call_getter::step_getter_call_of`, whose push is the frame's effect.)
    // Native bodies run in place.
    "in_place_native_value",
    "in_place_native_value_inline",
    // (Operators the Number row declines are no debt: the lane's answers are the one operator table,
    // `vm/operations/number_rows.rs`, that the staged numeric rows run on every stage, then the
    // operator's plan, `staged::operator_plan`, by `Vm::binary_without_guest`; and `Vm::unary` where
    // `Vm::unary_runs_no_guest` admits it.)
    // Element reads and writes in frame hooks. (A nested property read is no debt: the interpreter's
    // field read and the lane's nested record run one hit, `Vm::nested_field_without_guest`.)
    "row_index_read",
    "row_index_write",
    // Compiled tiers' fallbacks that step an operation directly.
    "activation_value_step",
    "body_step_packed_in_lane",
    // (No debt: an array step's effect, which the lane's `apply_step_value_in_lane` takes from
    // `staged::array_iteration::apply` through `Vm::iteration_effect`; closures, which every tier makes by
    // `Vm::closure_value`; and literals, whose lane makers are allocations over the VM's own site shape
    // and allocators, `Vm::object_site_shape` and `Vm::literal_array`, as `new_object_in_lane` is.)
];

/// The meaning ledger.
const MEANING: Ledger = Ledger {
    path: "staged/meaning_debt.txt",
    header: "# Meaning debt: each call of a routine that does an operation's meaning outside the staged rows\n\
        # (`tests/staged_guards/coverage/meaning.rs`, `every_operation_meaning_is_a_row`). Lines are\n\
        # `file routine count`; counts may only shrink, and a new line fails. Goal: an empty file.\n",
    grown: "new call of an operation's meaning outside its row; run the operation's staged row instead",
};

/// The calls of `routine` in `code`: `routine(` after no identifier character, not its definition.
fn calls_of(code: &str, routine: &str) -> usize {
    let call = format!("{routine}(");
    code.match_indices(&call)
        .filter(|(at, _)| {
            let before = &code[..*at];
            !before.ends_with(|c: char| ident_char(c)) && !before.ends_with("fn ")
        })
        .count()
}

/// The meaning debt of the tree, per (file, routine).
fn meaning_debt() -> DebtMap {
    let root = src_root();
    let mut debt = DebtMap::new();
    for file in debt_source_files(&root) {
        if !file.ends_with(".rs") || is_test_file(&file) {
            continue;
        }
        let source = std::fs::read_to_string(root.join(&file)).unwrap();
        let code = production_code(&source);
        for routine in MEANING_ROUTINES {
            let count = calls_of(code, routine);
            if count > 0 {
                debt.insert((file.clone(), (*routine).to_owned()), count);
            }
        }
    }
    debt
}

#[test]
fn a_call_is_counted_and_a_definition_is_not() {
    let code = "fn call_out(x) {}\nvm.call_out(a);\nlet f = my_call_out(b);\nVm::call_out(c);";
    assert_eq!(calls_of(code, "call_out"), 2);
}

/// Every operation's meaning is a staged row, which every tier specializes: the calls that answer one
/// in plain Rust only shrink, and a new one fails here.
#[test]
fn every_operation_meaning_is_a_row() {
    hold_ledger(&MEANING, meaning_debt());
}
