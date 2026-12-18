use super::*;
use crate::bytecode::{Class, Operand};

fn register(index: u16) -> Register {
    Register::from_raw(index)
}

type Row = Operation<u64, ()>;

#[test]
fn a_row_names_its_registers_its_locals_and_whether_it_leaves() {
    let moved: Row = Operation::Move {
        destination: register(1),
        source: register(2),
    };
    assert_eq!(
        moved.registers(),
        Some([Some(register(1)), Some(register(2))])
    );
    assert!(!moved.leaves() && !moved.uses_locals());
    let store: Row = Operation::StoreLocalPlain {
        source: register(3),
        slot: 0,
        result: Some(register(4)),
    };
    assert_eq!(
        store.registers(),
        Some([Some(register(3)), Some(register(4))])
    );
    assert!(store.uses_locals() && !store.leaves());
    let this: Row = Operation::LoadThis {
        destination: register(5),
    };
    assert_eq!(this.registers(), Some([Some(register(5)), None]));
    assert!(this.leaves() && !this.uses_locals());
    let numeric: Row = Operation::Number(NumberOperation::ToNumeric(ToNumericOperation {
        destination: register(6),
        source: register(7),
    }));
    assert_eq!(
        numeric.registers(),
        Some([Some(register(6)), Some(register(7))])
    );
    assert!(numeric.leaves());
    let step: Row = Operation::Number(NumberOperation::IncDec(IncDecOperation {
        destination: register(8),
        source: register(8),
        decrement: false,
        overflow: super::super::Overflow::Exit,
    }));
    assert_eq!(
        step.registers(),
        Some([Some(register(8)), Some(register(8))])
    );
    assert_eq!(Row::Jump.registers(), None);
}

/// The opcode classes that allocate, and so define a loop result and carry a boxed value.
const ALLOCATIONS: &[Class] = {
    use crate::bytecode::Class::*;
    &[
        MakeObject,
        MakeObject2,
        MakeObjectLiteral,
        MakeArray,
        Construct,
    ]
};

/// The opcode classes that define a loop result (besides the allocations).
const DEFINING: &[Class] = {
    use crate::bytecode::Class::*;
    &[
        LoadConst,
        Move,
        LoadCapture,
        Binary,
        NumericAdd,
        NumericMultiply,
        IncDec,
        Unary,
        ToNumeric,
        GetIndex,
        GetField,
        LoadEnvLocal,
        LoadName,
    ]
};

/// The opcode classes that lower in a loop without defining a loop result.
const LOWERED: &[Class] = {
    use crate::bytecode::Class::*;
    &[
        StoreCapture,
        RequireObjectCoercible,
        SetIndex,
        DefineArrayElement,
        Return,
        Jump,
        JumpFalse,
        JumpTrue,
        LoadThis,
    ]
};

/// The opcode classes that read values.
const READING: &[Class] = {
    use crate::bytecode::Class::*;
    &[
        CountedLoop,
        Move,
        IncDec,
        Unary,
        ToNumeric,
        Binary,
        NumericAdd,
        NumericMultiply,
        JumpBinaryFalse,
        JumpFalse,
        JumpTrue,
        GetIndex,
        SetIndex,
    ]
};

/// The opcode classes that carry a boxed value (besides the allocations).
const BOXED: &[Class] = {
    use crate::bytecode::Class::*;
    &[
        GetIndex,
        GetField,
        Move,
        LoadCapture,
        LoadEnvLocal,
        LoadName,
        LoadThis,
    ]
};

/// Every opcode's loop-admission metadata, against the opcode families spelled out once
/// here: a table over the whole catalog, so a new opcode answers by its family or not at all.
#[test]
fn every_opcode_answers_the_loop_admission_questions_by_its_family() {
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).expect("every catalog index is an opcode");
        assert_loop_admission(op);
    }
    assert!(
        !Op::JumpBinaryFalse.lowers_in_loop(),
        "a two-value jump is bounded by its operator"
    );
}

fn assert_loop_admission(op: Op) {
    let class = op.class();
    let allocates = ALLOCATIONS.contains(&class);
    let defines = allocates || DEFINING.contains(&class);
    assert_eq!(op.allocates(), allocates, "{op:?}");
    assert_eq!(op.defines_loop_result(), defines, "{op:?}");
    assert_eq!(
        op.lowers_in_loop(),
        defines || LOWERED.contains(&class),
        "{op:?}"
    );
    assert_eq!(op.reads_values(), READING.contains(&class), "{op:?}");
    assert_eq!(
        op.carries_boxed_value(),
        allocates || BOXED.contains(&class),
        "{op:?}"
    );
}

fn value_reads(instruction: WideInstruction) -> Vec<Register> {
    instruction.value_registers().collect()
}

fn register_operand(index: Register) -> u16 {
    Operand::register(index).0
}

/// The registers a value-reading instruction reads come from its field layouts: register
/// fields and register operands, never an indexed access's receiver or a constant.
#[test]
fn value_registers_follow_the_field_layouts() {
    assert_eq!(
        value_reads(WideInstruction::new(Op::Move, 1, 2, 0, 0)),
        [register(2)]
    );
    assert_eq!(
        value_reads(WideInstruction::new(Op::JumpFalse, 6, 0, 0, 0)),
        [register(6)]
    );
    assert_eq!(
        value_reads(WideInstruction::new(Op::SetIndex, 3, 4, 5, 0)),
        [register(3), register(5)]
    );
    let (receiver, index) = (register_operand(register(2)), register_operand(register(7)));
    assert_eq!(
        value_reads(WideInstruction::new(Op::GetIndex, 1, receiver, index, 0)),
        [register(7)]
    );
}

#[test]
fn value_registers_of_numeric_operands_skip_constants() {
    let constant = Operand::constant(3).expect("a small pool index fits").0;
    let (left, right) = (register_operand(register(8)), register_operand(register(9)));
    assert_eq!(
        value_reads(WideInstruction::new(Op::NumericAdd, 1, left, right, 0)),
        [register(8), register(9)]
    );
    assert_eq!(
        value_reads(WideInstruction::new(Op::NumericAdd, 1, left, constant, 0)),
        [register(8)]
    );
}
