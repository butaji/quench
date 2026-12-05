//! The row selectors: each `staged::*_ROW` constant a tier selects a row by names the opcode whose
//! decode arm its doc names, so a record of that opcode decodes to that arm's variant.

use super::*;
use quench_runtime::bytecode::{MethodSite, Op, WideInstruction};
use quench_runtime::staged::{self, Constant, DecodeContext};

/// Each row constant a tier selects a row by (`staged::*_ROW`) names the opcode whose decode arm
/// its doc names: a record of that opcode decodes to that arm's variant. A constant naming another
/// opcode fails here, so a selector is a checked name of its row, not a second home of the opcode.
#[test]
fn row_selectors_decode_to_their_rows() {
    decodes_control_and_move_rows();
    decodes_table_reading_rows();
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

/// The call, compare, move, return and argument rows decode to their operations.
fn decodes_control_and_move_rows() {
    assert!(
        matches!(
            decoded(staged::forms::PLAIN_CALL_ROW, 3, 4, 5, 0),
            Some(Operation::Call(_))
        ),
        "PLAIN_CALL_ROW"
    );
    assert!(
        matches!(
            decoded(staged::COMPARE_JUMP_ROW, 0, 1, 2, 0),
            Some(Operation::CompareJump { .. })
        ),
        "COMPARE_JUMP_ROW"
    );
    assert!(
        matches!(
            decoded(staged::MOVE_ROW, 1, 2, 0, 0),
            Some(Operation::Move {
                destination: 1,
                source: 2
            })
        ),
        "MOVE_ROW"
    );
    assert!(
        matches!(
            decoded(Row::RETURN_ROW, 1, 0, 0, 0),
            Some(Operation::Return { source: 1 })
        ),
        "RETURN_ROW"
    );
    assert!(
        (0..8).any(|slot| matches!(
            decoded(staged::ARGUMENT_GET_ROW, 1, 2, 0, slot),
            Some(Operation::ArgumentGet {
                destination: 1,
                index: 2,
                ..
            })
        )),
        "ARGUMENT_GET_ROW"
    );
}

/// The rows whose decode reads a table of the program: a method call against its method-site table,
/// an element definition under the tier's allocation proof, and a constant load against its table.
fn decodes_table_reading_rows() {
    // A method call names its site in the program's method-site table, so it decodes against one.
    let sites = [MethodSite::plain(8, 3, 0, 2)];
    let methods = DecodeContext {
        constants: &[],
        constant_at: None,
        method_sites: &sites,
    };
    assert!(
        matches!(
            Row::decode(record(staged::METHOD_CALL_ROW, 3, 4, 5, 0), methods),
            Some(Operation::Call(_))
        ),
        "METHOD_CALL_ROW"
    );
    // An element definition is a literal row: its decoder reads it under the tier's allocation proof.
    assert!(
        matches!(
            Row::decode_literal_with(record(Row::DEFINE_ELEMENT_OP as u16, 1, 2, 0, 3), None, ()),
            Some(Operation::DefineElement {
                array: 2,
                index: 3,
                value: 1
            })
        ),
        "DEFINE_ELEMENT_OP"
    );
    // A constant load reads its constant from the program's table, so it decodes against one.
    let constants = [Constant::untyped(quench_runtime::Value::UNDEFINED)];
    let context = DecodeContext {
        constants: &constants,
        constant_at: None,
        method_sites: &[],
    };
    assert!(
        matches!(
            Row::decode(record(staged::LOAD_CONST_ROW, 1, 0, 0, 0), context),
            Some(Operation::LoadConst { destination: 1, .. })
        ),
        "LOAD_CONST_ROW"
    );
}

/// The numeric rows decode to a number operation for some operator immediate.
fn decodes_numeric_rows() {
    for (row, name) in [
        (staged::BINARY_ROW, "BINARY_ROW"),
        (staged::NUMERIC_ADD_ROW, "NUMERIC_ADD_ROW"),
        (staged::NUMERIC_MULTIPLY_ROW, "NUMERIC_MULTIPLY_ROW"),
    ] {
        // The immediate names the operator, which a numeric-arithmetic row must hold as its own.
        assert!(
            (0..64).any(|operator| matches!(
                decoded(row, 1, 2, 3, operator),
                Some(Operation::Number(_))
            )),
            "{name}"
        );
    }
}
