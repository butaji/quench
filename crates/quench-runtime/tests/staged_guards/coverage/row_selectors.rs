//! The row selectors: each `staged::*_ROW` constant a tier selects a row by names the opcode whose
//! decode arm its doc names, so a record of that opcode decodes to that arm's variant.

use super::*;
use quench_runtime::bytecode::{Atom, MethodSite, Op, Register, WideInstruction};
use quench_runtime::staged::{Constant, DecodeContext};

/// Each row constant a tier selects a row by (`staged::*_ROW`) names the opcode whose decode arm
/// its doc names: a record of that opcode decodes to that arm's variant. A constant naming another
/// opcode fails here, so a selector is a checked name of its row, not a second home of the opcode.
#[test]
fn row_selectors_decode_to_their_rows() {
    decodes_call_and_compare_rows();
    decodes_move_and_return_rows();
    decodes_argument_row();
    decodes_method_call_row();
    decodes_define_element_row();
    decodes_load_const_row();
    decodes_numeric_rows();
}

/// The record of opcode `row` with operands `a`, `b`, `c` and immediate `imm`.
fn record(row: u16, a: u16, b: u16, c: u16, imm: u32) -> WideInstruction {
    WideInstruction::new(Op::from_index(row as usize).unwrap(), a, b, c, imm)
}

/// The operation the record of `row` decodes to, for a row that reads no table.
fn decoded(row: u16, a: u16, b: u16, c: u16, imm: u32) -> Option<Row> {
    Row::of(record(row, a, b, c, imm))
}

/// The plain call and the compare-and-jump rows decode to their operations.
fn decodes_call_and_compare_rows() {
    assert!(
        decoded(quench_runtime::bytecode::index::CALL, 3, 4, 5, 0).is_some_and(|op| op.as_call().is_some()),
        "quench_runtime::bytecode::index::CALL"
    );
    assert!(
        decoded(quench_runtime::bytecode::index::JUMP_BINARY_FALSE, 0, 1, 2, 0).is_some_and(|op| op.as_compare_jump().is_some()),
        "quench_runtime::bytecode::index::JUMP_BINARY_FALSE"
    );
}

/// The move and return rows decode to their operations.
fn decodes_move_and_return_rows() {
    assert!(
        decoded(quench_runtime::bytecode::index::MOVE, 1, 2, 0, 0)
            .and_then(Row::as_move)
            .is_some_and(|m| {
                m.destination == Register::from_raw(1) && m.source == Register::from_raw(2)
            }),
        "quench_runtime::bytecode::index::MOVE"
    );
    // The return selector belongs to the opcode catalog. It must identify
    // exactly the same single row as the catalog's representative.
    let returns = (0..Op::COUNT).filter_map(Op::from_index).filter(|op| op.is_return());
    assert!(returns.eq([quench_runtime::bytecode::RETURN_ROW]));
    assert!(
        decoded(quench_runtime::bytecode::RETURN_ROW as u16, 1, 0, 0, 0)
            .and_then(Row::as_return)
            .is_some_and(|r| r.source == Register::from_raw(1)),
        "RETURN_ROW"
    );
}

/// The argument row decodes to an argument read for some slot.
fn decodes_argument_row() {
    assert!(
        (0..8).any(|slot| {
            decoded(quench_runtime::bytecode::index::ARGUMENT_GET, 1, 2, 0, slot)
                .and_then(Row::as_argument_get)
                .is_some_and(|a| {
                    a.destination == Register::from_raw(1) && a.index == Register::from_raw(2)
                })
        }),
        "quench_runtime::bytecode::index::ARGUMENT_GET"
    );
}

/// A method call names its site in the program's method-site table, so it decodes against one.
fn decodes_method_call_row() {
    let sites = [MethodSite::plain(Atom::from_raw(8), 3, 0, 2)];
    let methods = DecodeContext {
        constants: &[],
        constant_at: None,
        method_sites: &sites,
    };
    assert!(
        Row::decode(record(quench_runtime::bytecode::index::CALL_METHOD, 3, 4, 5, 0), methods).is_some_and(|op| op.as_call().is_some()),
        "quench_runtime::bytecode::index::CALL_METHOD"
    );
}

/// An element definition is a literal row: its decoder reads it under the tier's allocation proof.
fn decodes_define_element_row() {
    assert!(
        Row::decode_literal_with(record(Row::DEFINE_ELEMENT_OP as u16, 1, 2, 0, 3), None, || ())
            .and_then(Row::as_define_element)
            .is_some_and(|d| {
                d.array == Register::from_raw(2)
                    && d.index == 3
                    && d.value == Register::from_raw(1)
            }),
        "DEFINE_ELEMENT_OP"
    );
}

/// A constant load reads its constant from the program's table, so it decodes against one.
fn decodes_load_const_row() {
    let constants = [Constant::untyped(quench_runtime::Value::UNDEFINED)];
    let context = DecodeContext {
        constants: &constants,
        constant_at: None,
        method_sites: &[],
    };
    assert!(
        Row::decode(record(quench_runtime::bytecode::index::LOAD_CONST, 1, 0, 0, 0), context)
            .and_then(Row::as_load_const)
            .is_some_and(|l| l.destination == Register::from_raw(1)),
        "quench_runtime::bytecode::index::LOAD_CONST"
    );
}

/// The numeric rows decode to a number operation for some operator immediate.
fn decodes_numeric_rows() {
    for (row, name) in [
        (quench_runtime::bytecode::index::BINARY, "quench_runtime::bytecode::index::BINARY"),
        (quench_runtime::bytecode::index::NUMERIC_ADD, "quench_runtime::bytecode::index::NUMERIC_ADD"),
        (quench_runtime::bytecode::index::NUMERIC_MULTIPLY, "quench_runtime::bytecode::index::NUMERIC_MULTIPLY"),
    ] {
        // The immediate names the operator, which a numeric-arithmetic row must hold as its own.
        assert!(
            (0..64).any(|operator| decoded(row, 1, 2, 3, operator).is_some_and(|op| op.as_number().is_some())),
            "{name}"
        );
    }
}
