//! Compare the registers, slots and credit at every possible interruption.
use super::*;
use crate::bytecode::{Op, WideInstruction as I};
use crate::staged::affine_store::AffineStore;
use crate::vm::operations::binary_operator::{Addition, LessEqualThan, LessThan, Subtraction};

const LITERAL: usize = 2;
const STORE: usize = 3;

fn rows(test: u32) -> [I; 6] {
    let offset = Operand::constant(0).unwrap().0;
    [
        I::new(Op::JumpBinaryFalse, test as u16, 3, 4, 6),
        I::new(Op::Binary, 1, 3, offset, Subtraction),
        I::new(Op::LoadConst, 2, 0, 0, 1),
        I::new(Op::SetIndex, 2, 0, 1, 0),
        I::new(Op::Binary, 3, 3, 5, Addition),
        I::new(Op::Jump, 0, 0, 0, 0),
    ]
}

#[test]
fn only_the_complete_recurrence_can_repeat() {
    let mut code = rows(LessEqualThan);
    assert!(AffineStore::install(&code, LITERAL).is_some());
    for register in [1, 2, 3] {
        code[4] = I::new(Op::Binary, 3, 3, register, Addition);
        assert!(AffineStore::install(&code, LITERAL).is_none());
    }
    let mut code = rows(LessEqualThan);
    code[5] = I::new(Op::Jump, 0, 0, 0, 1);
    assert!(AffineStore::install(&code, LITERAL).is_none());
}

fn check(test: u32, stride: i32, fuel: u32, expected: u32) {
    let code = rows(test);
    let mode = AffineStore::install(&code, LITERAL).unwrap();
    let mut heap = Heap::new();
    let mut initial = [Value::integer(0); 16];
    initial[0] = Value::TRUE;
    let array = array_of(&mut heap, &initial);
    let mut frame = probe([array, Value::integer(0), Value::TRUE], Type::ANY);
    frame.registers.extend([1, 13, stride].map(|n| Value::integer(n).to_bits()));
    frame.hooks.chain = Some(0);
    // SAFETY: this mode is the pair from the same validated code above.
    let plan = unsafe { AffineStore::installed(mode) }.unwrap();
    let store = Operation::decode_element(code[STORE]).unwrap();
    let mut stage = Concrete::reading(&heap);
    let offset = |op: Operand| (op.constant_index() == Some(0)).then_some(1);
    let spent = plan.repeat(&mut stage, &mut frame, store, offset, fuel).unwrap_or(0);
    assert_eq!(spent, expected);
    let mut index = 0;
    for _ in 0..expected {
        index += stride;
        initial[index as usize] = Value::TRUE;
    }
    assert_eq!(frame.registers[1], Value::integer(index).to_bits());
    assert_eq!(frame.registers[3], Value::integer(index + 1).to_bits());
    let elements = heap.array(array).unwrap().elements(&heap.extras_arena);
    assert_eq!(elements.others_count(&heap.element_arena), 1 + expected);
    for (i, word) in initial.into_iter().enumerate() {
        assert_eq!(elements.get(&heap.element_arena, i), Some(word));
    }
}

#[test]
fn a_strided_prefix_matches_scalar_writes_at_each_fuel_boundary() {
    for fuel in 0..=6 {
        check(LessEqualThan, 3, fuel, fuel.min(4));
        check(LessThan, 3, fuel, fuel.min(3));
    }
    for stride in [0, -1, i32::MAX] {
        check(LessEqualThan, stride, u32::MAX, 0);
    }
}
