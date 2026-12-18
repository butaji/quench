use super::*;
use crate::bytecode::Op;
use crate::{Value, staged::Constant};

#[test]
fn unknown_loop_limits_cannot_mutate_captures() {
    use super::super::{Abstract, AbstractFrame, Slot, step};
    let mut stage = Abstract::default();
    let mut frame = AbstractFrame::new(6, Slot::ANY);
    frame.slots.fill(Slot::ANY);
    for instruction in [
        WideInstruction::new(Op::CountedLoopPrep, 0, 0, 0, 3),
        WideInstruction::new(Op::CountedLoopStep, 5, 0, 0, 1),
    ] {
        step(
            &mut stage,
            &mut frame,
            &[instruction],
            DecodeContext::EMPTY,
            None,
        );
        assert!(!stage.bindings_escaped());
        assert!(!stage.escaped());
    }
}

#[test]
fn only_a_total_unobserved_fill_covers_the_array() {
    use WideInstruction as I;
    let constants = [1, 7, 2].map(|n| Constant::untyped(Value::integer(n)));
    let context = DecodeContext {
        constants: &constants,
        ..DecodeContext::EMPTY
    };
    let code = [
        I::new(Op::MakeArray, 0, 0, 1, 7),
        I::new(Op::LoadConst, 1, 0, 0, 0),
        I::new(Op::LoadConst, 2, 0, 0, 1),
        I::new(Op::LoadConst, 3, 0, 0, 0),
        I::new(Op::CountedLoopPrep, 1, 0, 0, 9),
        I::new(Op::Move, 6, 1, 0, 0),
        I::new(Op::LoadConst, 7, 0, 0, 0),
        I::new(Op::SetIndex, 7, 0, 6, 0),
        I::new(Op::CountedLoopStep, 6, 1, 0, 6),
    ];
    assert_eq!(counted(&code, 0, context), Some(7));
    for (pc, replacement) in [
        (1, I::new(Op::LoadConst, 1, 0, 0, 2)),
        (2, I::new(Op::LoadConst, 2, 0, 0, 2)),
        (3, I::new(Op::LoadConst, 3, 0, 0, 2)),
        (6, I::new(Op::LoadConst, 6, 0, 0, 0)),
        (6, I::new(Op::GetIndex, 7, 0, 6, 0)),
        (7, I::new(Op::SetIndex, 7, 0, 7, 0)),
        (8, I::new(Op::CountedLoopStep, 6, 1, 0, 7)),
    ] {
        let mut partial = code;
        partial[pc] = replacement;
        assert_eq!(counted(&partial, 0, context), None);
    }
}

#[test]
fn stores_in_index_order_fill_a_table_constructor() {
    use WideInstruction as I;
    let constants = [1, 2].map(|n| Constant::untyped(Value::integer(n)));
    let context = DecodeContext {
        constants: &constants,
        ..DecodeContext::EMPTY
    };
    let make = I::new(Op::MakeArray, 0, 0, 1, 0);
    let code = [
        make,
        I::new(Op::LoadConst, 1, 0, 0, 0),
        I::new(Op::LoadConst, 2, 0, 0, 1),
        I::new(Op::SetIndex, 2, 0, 1, 0),
        I::new(Op::LoadConst, 1, 0, 0, 1),
        I::new(Op::LoadConst, 3, 0, 0, 1),
        I::new(Op::SetIndex, 3, 0, 1, 0),
    ];
    assert_eq!(literal_stored(make, &code[1..], context), Some(2));
    let repeated = [
        make,
        code[1],
        code[2],
        code[3],
        I::new(Op::LoadConst, 1, 0, 0, 0),
        I::new(Op::SetIndex, 3, 0, 1, 0),
    ];
    assert_eq!(literal_stored(make, &repeated[1..], context), Some(1));
    let read_first = [
        make,
        I::new(Op::Move, 4, 0, 0, 0),
        code[1],
        code[2],
        code[3],
    ];
    assert_eq!(literal_stored(make, &read_first[1..], context), None);
}
