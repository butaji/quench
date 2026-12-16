use super::*;
use crate::bytecode::Op;

/// Each allocation opcode decodes to its row with the operands the catalog fixes, and
/// no other opcode decodes.
#[test]
fn allocation_opcodes_decode_to_their_rows() {
    let literal = WideInstruction::new(Op::MakeObjectLiteral, 4, 1, 3, 9);
    assert_eq!(
        Allocation::decode(literal, &[]),
        Some((
            4,
            Allocation::ObjectLiteral {
                site: 9,
                window: RegisterWindow { base: 1, count: 3 }
            }
        ))
    );
    let closure = WideInstruction::new(Op::MakeClosure, 2, 0, 0, 7);
    assert_eq!(
        Allocation::decode(closure, &[]),
        Some((2, Allocation::Closure { function: 7 }))
    );
    let template = WideInstruction::new(Op::MakeLiteralTemplate, 5, 0, 0, 3);
    assert_eq!(
        Allocation::decode(template, &[]),
        Some((5, Allocation::Template { template: 3 }))
    );
    let concat = WideInstruction::new(Op::StringConcat, 6, 2, 2, 0);
    assert_eq!(
        Allocation::decode(concat, &[]),
        Some((
            6,
            Allocation::Concat {
                window: RegisterWindow { base: 2, count: 2 }
            }
        ))
    );
    assert_eq!(
        Allocation::decode(WideInstruction::new(Op::Move, 1, 2, 0, 0), &[]),
        None
    );
}

/// Decodes `op` with destination register 3 and the operands `b`, `c` and `imm`.
fn decode_into_three(
    op: Op,
    b: Register,
    c: Register,
    imm: u32,
) -> Option<(Register, Allocation)> {
    Allocation::decode(WideInstruction::new(op, 3, b, c, imm), &[])
}

#[test]
fn the_empty_object_and_object_pair_decode_to_rows() {
    assert_eq!(
        decode_into_three(Op::MakeObject, 0, 0, 0),
        Some((3, Allocation::Empty))
    );
    assert_eq!(
        decode_into_three(Op::MakeObject2, 1, 2, 5),
        Some((
            3,
            Allocation::ObjectPair {
                site: 5,
                first: 1,
                second: 2
            }
        ))
    );
}

#[test]
fn constant_and_literal_arrays_decode_to_rows() {
    assert_eq!(
        decode_into_three(Op::MakeConstArray, 2, 0, 5),
        Some((
            3,
            Allocation::ConstArray {
                constant: ConstantId::from_raw(5),
                count: 2
            }
        ))
    );
    assert_eq!(
        decode_into_three(Op::MakeArray, 0, 0, 4),
        Some((
            3,
            Allocation::Array {
                length: 4,
                numbers: false,
                one_based: false,
            }
        ))
    );
    assert_eq!(
        decode_into_three(Op::CreateRegExpLiteral, 0, 0, 6),
        Some((
            3,
            Allocation::RegExp {
                site: 6,
                callee: None
            }
        ))
    );
    assert!(matches!(
        decode_into_three(Op::StringConcat, 1, 1, 0),
        Some((3, Allocation::Concat { .. }))
    ));
    assert!(decode_into_three(Op::Jump, 0, 0, 0).is_none());
}

#[test]
fn regexp_literals_name_their_callee_field() {
    let argument = decode_into_three(
        Op::CreateRegExpLiteral,
        5 + crate::bytecode::OPTIONAL_REGISTER_BIAS,
        0,
        6,
    );
    assert_eq!(
        argument,
        Some((
            3,
            Allocation::RegExp {
                site: 6,
                callee: Some(5)
            }
        )),
        "field B names the call's callee"
    );
}

/// The `MakeArray` of `length` elements, whose definitions follow it.
fn array_literal(length: u32) -> WideInstruction {
    WideInstruction::new(Op::MakeArray, 4, 0, 0, length)
}

/// The definition of element `index` of the array in register 4, holding `value`.
fn define_element(value: Register, index: u32) -> WideInstruction {
    WideInstruction::new(Op::DefineArrayElement, value, 4, 0, index)
}

/// A `MakeArray` whose definitions follow it in order is the `ArrayOf` row over their
/// registers, which need not be contiguous.
#[test]
fn an_array_literal_decodes_to_its_element_registers() {
    let rows = [
        define_element(9, 0),
        define_element(2, 1),
        define_element(7, 2),
    ];
    let Some((
        4,
        Allocation::ArrayOf {
            elements,
            one_based: false,
        },
    )) = Allocation::decode(array_literal(3), &rows)
    else {
        panic!("fused")
    };
    assert_eq!(elements.registers(), &[9, 2, 7]);
    assert_eq!(
        Allocation::decode(array_literal(0), &rows),
        Some((
            4,
            Allocation::Array {
                length: 0,
                numbers: false,
                one_based: false,
            }
        ))
    );
}

/// The array of three holes a literal decodes to when its definitions do not fuse.
fn holes_of_three() -> Option<(Register, Allocation)> {
    Some((
        4,
        Allocation::Array {
            length: 3,
            numbers: false,
            one_based: false,
        },
    ))
}

/// A definition missing or misordered leaves the array of holes.
#[test]
fn a_literal_with_a_definition_missing_or_misordered_stays_an_array_of_holes() {
    let rows = [
        define_element(9, 0),
        define_element(2, 1),
        define_element(7, 2),
    ];
    assert_eq!(
        Allocation::decode(array_literal(3), &rows[..2]),
        holes_of_three(),
        "a definition is missing"
    );
    assert_eq!(
        Allocation::decode(array_literal(3), &[rows[1], rows[0], rows[2]]),
        holes_of_three(),
        "out of order"
    );
}

/// A definition of the array itself, or of another array, leaves the array of holes.
#[test]
fn a_literal_defining_itself_or_another_array_stays_an_array_of_holes() {
    let rows = [
        define_element(9, 0),
        define_element(2, 1),
        define_element(7, 2),
    ];
    assert_eq!(
        Allocation::decode(array_literal(3), &[rows[0], define_element(4, 1), rows[2]]),
        holes_of_three(),
        "the array is its own element"
    );
    assert_eq!(
        Allocation::decode(
            array_literal(3),
            &[
                rows[0],
                WideInstruction::new(Op::DefineArrayElement, 2, 5, 0, 1),
                rows[2]
            ]
        ),
        holes_of_three(),
        "another array's definition"
    );
}

#[test]
fn a_literal_past_the_window_stays_an_array_of_holes() {
    let long: Vec<_> = (0..=crate::bytecode::ARRAY_LITERAL_WINDOW as u32)
        .map(|index| define_element(index as u16 + 8, index))
        .collect();
    assert_eq!(
        Allocation::decode(array_literal(long.len() as u32), &long),
        Some((
            4,
            Allocation::Array {
                length: long.len() as u32,
                numbers: false,
                one_based: false,
            }
        )),
        "past the window"
    );
}
