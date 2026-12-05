use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::property::StoreArm;
use quench_runtime::staged::{BinaryClass, Constant, DecodeContext, Operation};
use quench_runtime::vm::global_facts::LexicalSlot;
pub(crate) mod fields;
use fields::{field_row, field_store_row};
pub(crate) use fields::{site_read_row, site_store_row, stores_field};
pub(crate) mod number_rows;
pub(crate) use number_rows::{numeric_row, staged_binary, staged_unary};

/// The row kind of a `Binary`'s operator class (`staged::BinaryClass`, the one classification of the operators):
/// an arithmetic, bitwise or remainder operator's row. A relation as a value, or any other operator, has no Number row.
pub(crate) fn kind_of(class: BinaryClass) -> Option<Kind> {
    match class {
        BinaryClass::Arithmetic(op) => Some(arithmetic_kind(op)),
        BinaryClass::Remainder => Some(Kind::Rem),
        BinaryClass::Bitwise(op) => Some(bitwise_kind(op)),
        BinaryClass::Relation(_) | BinaryClass::Other => None,
    }
}

/// The row kind of a Number arithmetic operator.
fn arithmetic_kind(op: quench_runtime::vm::operations::NumberArithmetic) -> Kind {
    use quench_runtime::vm::operations::NumberArithmetic;
    match op {
        NumberArithmetic::Add => Kind::Add,
        NumberArithmetic::Subtract => Kind::Sub,
        NumberArithmetic::Multiply => Kind::Mul,
        NumberArithmetic::Divide => Kind::Div,
    }
}

/// The row kind of a Number bitwise operator.
fn bitwise_kind(op: quench_runtime::vm::operations::NumberBitwise) -> Kind {
    use quench_runtime::vm::operations::NumberBitwise;
    match op {
        NumberBitwise::And => Kind::And,
        NumberBitwise::Or => Kind::Or,
        NumberBitwise::Xor => Kind::Xor,
        NumberBitwise::ShiftLeft => Kind::Shl,
        NumberBitwise::ShiftRight => Kind::Shr,
        NumberBitwise::ShiftRightUnsigned => Kind::UShr,
    }
}

/// The row kind of a Number relation: the compare-and-jump rows and the relational `kind_of` both take it.
pub(crate) fn relation_kind(relation: quench_runtime::vm::operations::NumberRelation) -> Kind {
    use quench_runtime::vm::operations::NumberRelation;
    match relation {
        NumberRelation::LessThan => Kind::Lt,
        NumberRelation::LessEqual => Kind::Le,
        NumberRelation::GreaterThan => Kind::Gt,
        NumberRelation::GreaterEqual => Kind::Ge,
        NumberRelation::Equal => Kind::Eq,
        NumberRelation::NotEqual => Kind::Ne,
    }
}

pub(crate) mod decoded;
pub(crate) use decoded::{Decoded, Folded, HolderArm, HolderArms, Source};

/// The Number a function's constant table holds at an index: the caller's for a region's own
/// instructions, the callee's for an inlined body (`inline_plan`).
pub(crate) type Numbers<'a> = &'a dyn Fn(usize) -> Option<f64>;

pub(crate) fn source(
    numbers: Numbers,
    operand: quench_runtime::bytecode::Operand,
) -> Result<Source, String> {
    match operand.kind() {
        Some(OperandKind::Register) => Ok(Source::Register(operand.payload())),
        Some(OperandKind::Constant) => numbers(usize::from(operand.payload()))
            .map(|number| Source::Constant(Value::number(number).to_bits()))
            .ok_or_else(|| "operand: constant that is no Number".to_string()),
        other => Err(format!("operand: {other:?}")),
    }
}

/// The staged operation `instruction` denotes, decoded from its own fields alone (`DecodeContext::EMPTY`):
/// the dispatch key of the planner's rows. `None` where the opcode has no such operation without a table
/// or no decoder; those rows keep their class arm (a derivation debt, marked where they are).
pub(crate) fn staged_of(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::decode(instruction, quench_runtime::staged::DecodeContext::EMPTY)
}

pub(crate) fn binary(numbers: Numbers, instruction: WideInstruction) -> Result<Decoded, String> {
    let operator = instruction.binary_operator();
    let kind = kind_of(BinaryClass::of_operator(operator))
        .ok_or_else(|| format!("{:?}:{operator}", instruction.op()))?;
    Ok(Decoded::number(
        kind,
        Some(instruction.result_register()),
        Some(source(numbers, instruction.operand_b())?),
        Some(source(numbers, instruction.operand_c())?),
        None,
    ))
}

/// The row of a comparison jump that fails to its target (a negated `CompareJump`): its staged
/// comparison as the row's relation; any other comparison is the step's.
pub(crate) fn relation_jump(
    numbers: Numbers,
    instruction: WideInstruction,
    comparison: quench_runtime::staged::compare::Comparison,
    (left, right): (
        quench_runtime::bytecode::Operand,
        quench_runtime::bytecode::Operand,
    ),
) -> Result<Decoded, String> {
    use quench_runtime::staged::compare::Comparison;
    let kind = match comparison {
        Comparison::Relation { relation, .. } => relation_kind(relation),
        Comparison::Equality { negated: false, .. } => Kind::Eq,
        Comparison::Equality { negated: true, .. } => Kind::Ne,
        _ => return Err("comparison: not a Number relation".to_string()),
    };
    Ok(Decoded::number(
        kind,
        None,
        Some(source(numbers, left)?),
        Some(source(numbers, right)?),
        Some(instruction.jump_target()),
    ))
}

/// The row of a comparison jump no Number relation names (`BIT_TEST`, `NULLISH_EQ`/`NULLISH_NE`, `BOOL_TRUE`/`BOOL_FALSE`):
/// `if (a & b)`, a loose test against `null` or `undefined` (`nullish_comparison`, the one derivation the lane
/// shares), and `a === true` or `a === false` against a constant Boolean. The row runs the staged step of the same
/// comparison, so each test reads only the operands it names.
pub(crate) fn test_row(
    numbers: Numbers,
    known: Known,
    instruction: WideInstruction,
) -> Option<Decoded> {
    use quench_runtime::{staged::compare::Comparison, vm::operations::NumberBitwise};
    let Some((comparison, left, right)) =
        quench_runtime::staged::meaning_facts::negated_comparison_jump(
            staged_of(instruction).as_ref(),
        )
    else {
        return None;
    };
    match comparison {
        Comparison::Bitwise(NumberBitwise::And) => Some(Decoded::number(
            Kind::BitTest,
            None,
            Some(source(numbers, left).ok()?),
            Some(source(numbers, right).ok()?),
            Some(instruction.jump_target()),
        )),
        Comparison::Equality { strict: false, .. } => nullish_test(known, instruction),
        Comparison::Equality {
            strict: true,
            negated: false,
        } => boolean_row(known, instruction, (left, right)),
        _ => None,
    }
}

/// The row of a strict identity test against a constant Boolean (`boolean_test`), leaving at the jump's target.
fn boolean_row(
    known: Known,
    instruction: WideInstruction,
    operands: (
        quench_runtime::bytecode::Operand,
        quench_runtime::bytecode::Operand,
    ),
) -> Option<Decoded> {
    boolean_test(known, operands).map(|(kind, register)| {
        Decoded::number(
            kind,
            None,
            Some(Source::Register(register)),
            None,
            Some(instruction.jump_target()),
        )
    })
}

/// The nullish row of a loose equality with `null` or `undefined` (`nullish_comparison`), negated where it is `!=`.
fn nullish_test(known: Known, instruction: WideInstruction) -> Option<Decoded> {
    let nullish =
        crate::compiled::nullish_comparison(&known.program.constants, instruction, |_| {
            quench_runtime::typed_ir::Type::ANY
        })?;
    let kind = if nullish.negated {
        Kind::NullishNe
    } else {
        Kind::NullishEq
    };
    Some(Decoded::number(
        kind,
        None,
        Some(Source::Register(nullish.source)),
        None,
        Some(instruction.jump_target()),
    ))
}

/// The Boolean identity test a register `===` a constant Boolean is: its row kind and the register.
fn boolean_test(
    known: Known,
    (left, right): (
        quench_runtime::bytecode::Operand,
        quench_runtime::bytecode::Operand,
    ),
) -> Option<(Kind, Register)> {
    let constant = |operand: quench_runtime::bytecode::Operand| {
        (operand.kind() == Some(OperandKind::Constant))
            .then(|| known.constants.get(usize::from(operand.payload())).copied())
            .flatten()
            .filter(|value| *value != Value::DELETED)
    };
    let (register, expected) = match (left.register_index(), right.register_index()) {
        (Some(register), None) => (register, constant(right)?),
        (None, Some(register)) => (register, constant(left)?),
        _ => return None,
    };
    if expected == Value::TRUE {
        Some((Kind::BoolTrue, register))
    } else if expected == Value::FALSE {
        Some((Kind::BoolFalse, register))
    } else {
        None
    }
}

pub(crate) fn load_const(
    numbers: Numbers,
    destination: Register,
    index: usize,
) -> Result<Decoded, String> {
    let number = numbers(index).ok_or_else(|| "LoadConst: not a Number".to_string())?;
    let word = Source::Constant(Value::number(number).to_bits());
    Ok(Decoded::number(
        Kind::Move,
        Some(destination),
        Some(word),
        None,
        None,
    ))
}

#[path = "decode/access.rs"]
mod access;
use self::access::*;

/// The row of the activation's `this`, which every run reads live.
fn this_row(instruction: WideInstruction) -> Option<Decoded> {
    (!instruction.writes_current_this())
        .then(|| Decoded::heap(Heap::This, Some(instruction.result_register()), None, None))
}

/// The row of a local slot's read, which every run reads live.
fn load_local_row(instruction: WideInstruction) -> Option<Decoded> {
    let slot = u16::try_from(instruction.local_slot()).ok()?;
    Some(Decoded::heap(
        Heap::LoadLocal(slot),
        Some(instruction.result_register()),
        None,
        None,
    ))
}

/// The row of a local slot's store; a store that also defines a register (`optional_register_b`) is the
/// interpreter's.
fn store_local_row(instruction: WideInstruction) -> Option<Decoded> {
    let slot = u16::try_from(instruction.local_slot())
        .ok()
        .filter(|_| instruction.optional_register_b().is_none())?;
    Some(Decoded::heap(
        Heap::StoreLocal(slot),
        None,
        Some(Source::Register(instruction.register_a())),
        None,
    ))
}

/// `WasmBranchTable` (`Step::Switch`): the selector register (`a`) and the table's slot count (`hole`). Its entries are
/// the `Jump`s after it, slots `0..=hole`; the planner lays a compare tree over them (`function::switch`).
fn switch_row(instruction: WideInstruction) -> Option<Decoded> {
    (instruction.op().control_flow_layout()
        == quench_runtime::bytecode::ControlFlowLayout::BranchTable)
        .then(|| Decoded {
            hole: u64::from(instruction.imm()),
            a: Some(Source::Register(instruction.register_a())),
            ..Decoded::step(Step::Switch, None)
        })
}

/// The heap instructions: a capture, a dense element read or store, the proof that a base is an
/// array, the activation's `this` and its local slots, and the named ones (`named_row`).
// AUDIT(TOD-2539 #59) open work order (do it, then delete this comment; never delete it unfixed): Derive this heap-row kind
// match from row_catalog.rs, one table shared with the stencil dispatch.
pub(crate) fn heap_row(
    region: &LoopRegion,
    facts: Facts,
    known: Known,
    pc: u32,
    instruction: WideInstruction,
) -> Option<Decoded> {
    use quench_runtime::staged::meaning_facts::{HeapRow, heap_row_kind};
    match heap_row_kind(staged_of(instruction).as_ref()) {
        Some(HeapRow::Capture) => capture_load_row(facts, instruction),
        Some(HeapRow::CaptureStore) => capture_store_row(facts, instruction),
        Some(HeapRow::ElementRead) => index_read_row(region, facts, instruction),
        Some(HeapRow::ElementWrite) => Some(index_write_row(region, facts, instruction)),
        Some(HeapRow::This) => this_row(instruction),
        Some(HeapRow::LocalLoad) => load_local_row(instruction),
        Some(HeapRow::LocalStore) => store_local_row(instruction),
        None => named_row(region, facts, known, pc, instruction),
    }
}

/// The heap instructions that name a field or a global: a recorded or cached field read or store, a
/// membership test, and a global name's access (`globals`).
// HAND-WRITTEN [Meaning Binary; Operation Binary; Operation GetField; dispatches per opcode or row]
// Why: matches GetField and tests the Binary meaning and global name access to choose a named row.
// Delete by: a staged row query for named access replaces this chain, and Binary with a constant gets a staged row.
fn named_row(
    region: &LoopRegion,
    facts: Facts,
    known: Known,
    pc: u32,
    instruction: WideInstruction,
) -> Option<Decoded> {
    use quench_runtime::staged::meaning_facts::{denotes_binary, is_get_field_operation};
    let operation = staged_of(instruction);
    // A Binary with a Number constant operand has no staged row (the staged binary takes registers only), so the
    // membership row takes the meaning alone.
    if is_get_field_operation(operation.as_ref())
        && !instruction.returns_from_frame()
        && !instruction.writes_current_this()
    {
        field_row(region, facts, known, pc, instruction)
    } else if denotes_binary(instruction) {
        membership_row(known, pc, instruction, instruction.result_register())
    } else if instruction
        .op()
        .traits()
        .has(quench_runtime::bytecode::Traits::GLOBAL_NAME_ACCESS)
        // A script-top-level lexical reached by declaration index is a global access of its binding too.
        || quench_runtime::staged::global_lexical_access(instruction).is_some()
    {
        global_row(known, pc, instruction)
    } else if quench_runtime::staged::Operation::<u64, ()>::is_field_store(instruction) {
        field_store_row(known, instruction)
    } else {
        None
    }
}

/// The row of a `LoadConst` of a constant that is no Number (`undefined`, `null`, a boolean, a
/// string, a BigInt): the tagged word the compiling VM holds for it, written as it is
/// (`Source::Value`), where the VM has the program's constants (`Known::constants`).
fn value_row(known: Known, instruction: WideInstruction) -> Option<Decoded> {
    // The deleted marker is no constant's value: an image's table holds it for a constant it cannot name (`image_body`).
    let table = |index: usize| {
        known
            .constants
            .get(index)
            .filter(|value| **value != Value::DELETED)
            .map(|value| Constant::untyped(*value))
    };
    let context = DecodeContext {
        constant_at: Some(&table),
        ..DecodeContext::EMPTY
    };
    let Some((destination, constant)) = quench_runtime::staged::meaning_facts::load_const_parts(
        Operation::<(), ()>::decode(instruction, context).as_ref(),
    ) else {
        return None;
    };
    (instruction.result_flags() == 0).then(|| {
        Decoded::number(
            Kind::Move,
            Some(destination),
            Some(Source::Value(constant.value.to_bits())),
            None,
            None,
        )
    })
}

/// The heap row of `instruction` where one takes it and it sets no result flags; a stored slot's row
/// declines to the lowering.
fn heap_decoded(
    region: &LoopRegion,
    facts: Facts,
    known: Known,
    pc: u32,
    instruction: WideInstruction,
    helpers: LaneHelpers,
) -> Option<Decoded> {
    heap_row(region, facts, known, pc, instruction)
        .filter(|_| instruction.result_flags() == 0)
        .map(|row| Decoded {
            declined: row
                .stored_slot_type()
                .map(|_| lowering(instruction, known, helpers)),
            ..row
        })
}

/// The row of `instruction` at `pc`: a numeric or heap row where one takes it, else the step the
/// interpreter's own operation makes (`steps`), so no instruction is refused.
pub(crate) fn decode(
    region: &LoopRegion,
    (facts, known): (Facts, Known),
    pc: u32,
    instruction: WideInstruction,
    helpers: LaneHelpers,
) -> Decoded {
    numeric_row(&|index| region.number_constant(index), instruction)
        .flatten()
        .or_else(|| test_row(&|index| region.number_constant(index), known, instruction))
        .or_else(|| switch_row(instruction))
        .or_else(|| heap_decoded(region, facts, known, pc, instruction, helpers))
        .or_else(|| value_row(known, instruction))
        .unwrap_or_else(|| {
            names(
                known,
                instanceof_arm(
                    known,
                    pc,
                    instruction,
                    decode_step(
                        pc,
                        instruction,
                        known,
                        (helpers, matches!(facts, Facts::Site)),
                    ),
                ),
            )
        })
}

/// The step `row` with the table of `typeof` result strings its fast arm reads (hole 2) where the VM has
/// one, else the helper step alone.
fn names(known: Known, row: Decoded) -> Decoded {
    match (row.step, known.typeof_names.first()) {
        (Some(Step::Fast(Heap::TypeofString)), Some(first)) => Decoded {
            hole: std::ptr::from_ref(first).addr() as u64,
            ..row
        },
        (Some(Step::Fast(Heap::TypeofString)), None) => Decoded {
            step: Some(Step::Helper),
            a: None,
            ..row
        },
        _ => row,
    }
}

/// Bits in a word's high half.
pub(crate) const HALF: u32 = 32;
/// The high 32 bits of an int word.
pub(crate) const INT_HIGH: u64 = quench_runtime::value::INT_TAG_HIGH as u64;

pub(crate) fn register_of(source: Source) -> Option<Register> {
    match source {
        Source::Register(register) => Some(register),
        Source::Constant(_) | Source::Value(_) => None,
    }
}
