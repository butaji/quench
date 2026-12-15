//! The operands of a decoded record, where it is the operation a fact names: tiers read a record's
//! registers, constants and lookups here, once, from the staged decode, never from its raw fields.

use crate::bytecode::{FieldLookup, Operand, Register, Traits, WideInstruction};
use crate::staged::meaning::{Meaning, means, performed};
use crate::staged::numeric::{
    ArithmeticMode, ArithmeticOperation, BitwiseOperation, IncDecOperation, IntCaseOperation,
    RemainderOperation, ToNumericOperation,
};
use crate::staged::protocol_classes::ClassStep;
use crate::staged::{Comparison, NumberOperation, Operation, Protocol};
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

/// The comparison and operands a decoded comparison jump (`CompareJump`) makes, where `operation` is one.
pub fn compared_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Comparison, Operand, Operand)> {
    let fields = operation?.as_compare_jump()?;
    Some((fields.comparison, fields.left, fields.right))
}

/// The Number relation a comparison jump's operator names (`==` included) and its operands, where `instruction` is one.
pub fn compared_relation_operands(
    instruction: WideInstruction,
) -> Option<(NumberRelation, Operand, Operand)> {
    let (_, left, right) =
        compared_operands(crate::staged::meaning::performed(instruction).as_ref())?;
    let relation = NumberRelation::from_operator(instruction.binary_operator_field())?;
    Some((relation, left, right))
}

/// The case slot a dense switch's `IntCase` writes, where `operation` is one.
pub fn int_case_destination<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation?.as_number()?.0 {
        NumberOperation::IntCase(IntCaseOperation { destination, .. }) => Some(destination),
        _ => None,
    }
}

/// The register a Number conversion to a numeric value reads (`ToNumeric`), where `operation` is one.
pub fn to_numeric_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation?.as_number()?.0 {
        NumberOperation::ToNumeric(ToNumericOperation { source, .. }) => Some(source),
        _ => None,
    }
}

/// The destination, source, `TYPEOF_NAMES` index and negation of a decoded `typeof` test (`TypeofTest`).
pub fn typeof_test_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, u64, bool)> {
    let fields = operation?.as_typeof_test()?;
    Some((fields.destination, fields.source, fields.index, fields.negated))
}

/// The operator, destination and operands of a decoded Number arithmetic row, where `operation` is one.
pub fn numeric_arithmetic_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(NumberArithmetic, Register, Operand, Operand)> {
    match operation?.as_number()?.0 {
        NumberOperation::Arithmetic(ArithmeticOperation {
            operation,
            destination,
            left,
            right,
            ..
        }) => Some((operation, destination, left, right)),
        _ => None,
    }
}

/// The operator, destination and operands of a decoded Number bitwise row, where `operation` is one.
pub fn numeric_bitwise_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(NumberBitwise, Register, Operand, Operand)> {
    match operation?.as_number()?.0 {
        NumberOperation::Bitwise(BitwiseOperation {
            operation,
            destination,
            left,
            right,
            mode: ArithmeticMode::Canonical,
        }) => Some((operation, destination, left, right)),
        _ => None,
    }
}

/// The left and right operands of a decoded canonical remainder (`%`, not its floor form), where `operation` is one.
pub fn canonical_remainder_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation?.as_number()?.0 {
        NumberOperation::Remainder(RemainderOperation {
            left,
            right,
            mode: ArithmeticMode::Canonical,
            ..
        }) => Some((left, right)),
        _ => None,
    }
}

/// The register an iterator result check reads (`RequireIteratorResult`), where `operation` is one.
pub fn iterator_result_checked<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_require_iterator_result()?.register)
}

/// The iterator a loop's cleanup entry holds (`IteratorCleanupPush`), where `operation` is one.
pub fn iterator_cleanup_pushed<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_iterator_cleanup_push()?.iterator)
}

/// The register a decoded Number decrement steps in place (`register--`, its destination the source), where
/// `operation` is one.
pub fn decremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation?.as_number()?.0 {
        NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: true,
            ..
        }) if destination == source => Some(destination),
        _ => None,
    }
}

/// The register a decoded Number increment steps in place (`register++`, its destination the source), where
/// `operation` is one.
pub fn incremented_in_place<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation?.as_number()?.0 {
        NumberOperation::IncDec(IncDecOperation {
            destination,
            source,
            decrement: false,
            ..
        }) if destination == source => Some(destination),
        _ => None,
    }
}

/// The register an `await` reads its value from, where `operation` is one.
pub fn awaited_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    let fields = operation?.as_suspend()?;
    match fields.kind {
        crate::staged::Suspension::Await => Some(fields.value),
        _ => None,
    }
}

/// The value and destination registers of a decoded plain `yield` (`Suspension::Yield`), where `operation` is one.
pub fn yield_parts<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, Register)> {
    let fields = operation?.as_suspend()?;
    match fields.kind {
        crate::staged::Suspension::Yield { .. } => Some((fields.value, fields.destination)),
        _ => None,
    }
}

/// The register a decoded `Return` returns, where `operation` is one.
pub fn returned_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_return()?.source)
}

/// The constant-pool index a `LoadConst` record loads, where `instruction` is one: decoding it
/// needs the tier's pool (`Operation::LoadConst`), so an analysis without one reads the index.
pub fn loaded_constant_index(instruction: WideInstruction) -> Option<usize> {
    means(instruction, Meaning::LoadConst).then(|| instruction.constant_index())
}

/// The register an `arguments[i]` read takes its index from (`ArgumentGet`), where `operation` is one.
pub fn argument_index<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_argument_get()?.index)
}

/// The destination and local slot of a checked local read (`LoadLocalChecked`), where `operation` is one.
pub fn loaded_local_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    let fields = operation?.as_load_local_checked()?;
    Some((fields.destination, fields.slot))
}

/// The operator and the two operand registers of a binary operator record (`Binary`), where `instruction` is one.
pub fn binary_operator_operands(instruction: WideInstruction) -> Option<(u32, Operand, Operand)> {
    means(instruction, Meaning::Binary).then(|| {
        (
            instruction.binary_operator(),
            instruction.operand_b(),
            instruction.operand_c(),
        )
    })
}

/// The atom and cache site of a by-name global read (`LoadName`, `LoadNameCall`), where `instruction` is one.
pub fn loaded_name_site(instruction: WideInstruction) -> Option<(u32, u16)> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, site, .. } => Some((atom, site)),
        _ => None,
    }
}

/// The function a `MakeClosure` record makes a closure of, where `instruction` is one.
pub fn made_closure_function(instruction: WideInstruction) -> Option<u32> {
    instruction
        .op()
        .traits()
        .has(Traits::MAKES_CLOSURE)
        .then(|| instruction.closure_function_index())
}

/// The lookup a decoded `GetField` reads, where `operation` is one.
pub fn read_field_lookup<W, P>(operation: Option<&Operation<W, P>>) -> Option<FieldLookup> {
    Some(operation?.as_get_field()?.lookup)
}

/// The lookup and destination register a decoded `GetField` reads a named field with, where `operation` is one.
pub fn read_field_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(FieldLookup, Register)> {
    let fields = operation?.as_get_field()?;
    Some((fields.lookup, fields.destination))
}

/// The record a `Jump` continues at, where `instruction` is one.
pub fn jump_destination(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::Jump)
}

/// The record a comparison jump (`CompareJump`) takes its jump to, where `instruction` is one.
pub fn compare_jump_target(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::CompareJump)
}

/// The register a decoded increment or decrement reads (`IncDec`, into a register or a numeric
/// local), where `operation` is one.
pub fn inc_dec_source<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(
            Operation::Number(NumberOperation::IncDec(IncDecOperation { source, .. }))
            | Operation::IncDecLocal { source, .. },
        ) => Some(*source),
        _ => None,
    }
}

/// The destination, base and key registers of a decoded for-in element read (`EnumeratedGet`), where it is one.
pub fn enumerated_read_registers<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, Register)> {
    let fields = operation?.as_enumerated_get()?;
    Some((fields.destination, fields.base, fields.key))
}

/// The object register, value register and atom of a decoded field definition (`DefineField`), where it is one.
pub fn defined_field<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, u32)> {
    let fields = operation?.as_protocol()?;
    let Protocol::Class(ClassStep::DefineField { atom, .. }) = fields.step else {
        return None;
    };
    let [Some(value), Some(object)] = fields.operands else {
        return None;
    };
    Some((object, value, atom))
}

/// The stored value and base registers of a named field store (`SetField`), where `instruction` is one.
pub fn field_store_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    instruction
        .op()
        .is_set_field()
        .then(|| (instruction.register_a(), instruction.register_b()))
}

/// The register a decoded `Move` copies, where `operation` is one.
pub fn copied_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_move()?.source)
}

/// The register a truth jump (`JumpTrue`, `JumpFalse`) tests, where `operation` is one.
pub fn jump_tested_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_jump_if()?.register)
}

/// The base and key operands of an element read (`ElementRead`, `ElementReadOperand`).
pub fn element_read_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation {
        Some(Operation::ElementRead { base, key, .. }) => Some((Operand::register(*base), *key)),
        Some(Operation::ElementReadOperand { base, key, .. }) => Some((*base, *key)),
        _ => None,
    }
}

/// The object register a `ForInStart` reads its key iterator from, where `operation` is one.
pub fn for_in_started_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    let fields = operation?.as_protocol()?;
    let [_, object] = fields.operands;
    match fields.step {
        Protocol::ForInStart => object,
        _ => None,
    }
}

/// The register a `GetAsyncIterator` reads its value from, where `operation` is one.
pub fn async_iterable_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    let fields = operation?.as_protocol()?;
    let [_, source] = fields.operands;
    match fields.step {
        Protocol::Value(crate::staged::protocol_values::ValueStep::GetAsyncIterator) => source,
        _ => None,
    }
}

fn jump_target_of(instruction: WideInstruction, meaning: Meaning) -> Option<usize> {
    means(instruction, meaning).then(|| instruction.jump_target() as usize)
}

/// The register and slot a plain local load reads (`LoadLocalPlain`), where `operation` is one.
pub fn loaded_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    let fields = operation?.as_load_local_plain()?;
    Some((fields.destination, fields.slot))
}

/// The source register and slot of a plain local store defining no register (`StoreLocalPlain`), where
/// `operation` is one.
pub fn stored_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    let fields = operation?.as_store_local_plain()?;
    fields.result.is_none().then_some((fields.source, fields.slot))
}

/// The register a decoded `RequireObjectCoercible` checks, where `operation` is one.
pub fn coerced_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    Some(operation?.as_require_object_coercible()?.register)
}

/// The record a `ForInNext` continues at once no key is left, where `instruction` is one.
pub fn for_in_exit_target(instruction: WideInstruction) -> Option<usize> {
    performed(instruction)
        .is_some_and(|op| op.as_for_in_next().is_some())
        .then(|| instruction.jump_target() as usize)
}
