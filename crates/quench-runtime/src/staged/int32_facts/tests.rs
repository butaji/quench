use super::*;
use crate::bytecode::{Op, Operand};
use crate::typed_ir::IntRange;
use crate::vm::operations::binary_operator::Addition;

#[test]
fn frame_proofs_replace_only_the_visited_row_across_word_boundaries() {
    let instruction = WideInstruction::new(Op::Return, 1, 0, 0, 0);
    let mut frame = AbstractFrame::new(65, Slot::ANY);
    let mut facts = Int32Facts::new(3, frame.slots.len(), Demand::Frame);
    frame.slots[0] = Slot::of_type(Type::INT32);
    frame.slots[64] = Slot::of_ints(IntRange::NON_NEGATIVE);
    facts.record(1, &frame, instruction);
    facts.record(2, &frame, instruction);
    frame.slots[0] = Slot::ANY;
    frame.slots[1] = Slot::of_type(Type::INT32);
    frame.slots[64] = Slot::of_ints(IntRange::WORD);
    facts.record(1, &frame, instruction);
    assert!(!facts.reaches(0));
    for (register, slot) in frame.slots.iter().enumerate() {
        let expected = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::INT32);
        assert_eq!(facts.holds(1, register), expected);
        assert_eq!(facts.holds(2, register), matches!(register, 0 | 64));
    }
}

#[test]
fn operand_projection_overwrites_only_demanded_facts_across_visits() {
    let constant = Operand::constant(0).unwrap().0;
    let code = [
        WideInstruction::new(Op::Binary, 2, 64, 1, Addition),
        WideInstruction::new(Op::JumpBinaryFalse, 0, 2, constant, 0),
        WideInstruction::new(Op::Return, 1, 0, 0, 0),
    ];
    let mut frame = AbstractFrame::new(65, Slot::ANY);
    let mut facts = Int32Facts::new(code.len(), frame.slots.len(), Demand::Operands);
    frame.slots.fill(Slot::of_ints(IntRange { min: 1, max: 2 }));
    for (pc, instruction) in code.into_iter().enumerate() {
        facts.record(pc, &frame, instruction);
        assert!(facts.reaches(pc));
        for register in 0..frame.slots.len() {
            let demanded = matches!((pc, register), (0, 64 | 1) | (1, 2));
            assert_eq!(facts.holds(pc, register), demanded);
        }
    }
    frame.slots[64] = Slot::ANY;
    facts.record(0, &frame, code[0]);
    assert!(!facts.holds(0, 64));
    assert!(facts.holds(0, 1));
    assert!(facts.holds(1, 2));
}
