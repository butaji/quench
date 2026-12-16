//! Which staged operation an instruction denotes, asked without its operand tables.
//!
//! `Operation::decode` needs the tier's constants for a `LoadConst` and its call records for a
//! call, and declines a few forms it leaves to the tier. A tier that only asks *which* operation
//! an instruction is (to pick a path, to scan a loop for effects) asks here instead of naming
//! opcodes: the semantics own the mapping from records to meanings, every tier reads it.

use super::frame_arm::{FrameArm, frame_arm};
use super::{DecodeContext, Operation};
use crate::bytecode::{Class, FieldLayout, InstructionField, Op, REGISTER_MASK, WideInstruction};

/// Declares `Meaning` and `means`: each variant is the predicate of the opcode `op` it stands for. `means` is one
/// exhaustive match over the variants, so a new meaning fails to compile until it has a predicate.
macro_rules! meaning_table {
    (
        $(#[$em:meta])*
        $vis:vis enum $name:ident {
            $($(#[$m:meta])* $variant:ident => |$op:ident| $body:expr),* $(,)?
        }
    ) => {
        $(#[$em])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        $vis enum $name {
            $($(#[$m])* $variant,)*
        }

        /// Whether `instruction` denotes an operation of `meaning`. A tier asks `means(instruction, meaning)` for each
        /// meaning it cares about.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub fn means(instruction: impl std::borrow::Borrow<WideInstruction>, meaning: $name) -> bool {
            let op = instruction.borrow().op();
            match meaning {
                $($name::$variant => {
                    let $op = op;
                    $body
                })*
            }
        }
    };
}

mod families;
pub use families::*;

meaning_table! {
    /// A family of staged operations. One record can mean more than one (a compare-jump is also a
    /// conditional jump), so a tier asks `means(instruction, meaning)` for each it cares about.
    pub enum Meaning {
        /// `Operation::LoadConst`, whatever the constant.
        LoadConst => |op| op.is_load_const(),
        /// A call through its forms (`Operation::Call`), not a construction.
        Call => |op| op.is_call(),
        /// A construction (`new`, `super(...)`).
        Construct => |op| op.class() == Class::Construct,
        /// `NumberOperation::IncDec` and its local-slot form.
        IncDec => |op| op.is_inc_dec(),
        /// Any unary operator.
        Unary => |op| op.is_unary(),
        /// Any binary operator record (arithmetic, bitwise, relational, equality).
        Binary => |op| op.is_binary(),
        /// `throw`.
        Throw => |op| op.is_throw(),
        /// A jump taken on a value's truth or a comparison (`JumpIf`, `CompareJump`).
        ConditionalJump => |op| op.is_js_conditional_jump(),
        /// A named field read or store.
        NamedFieldAccess => |op| op.is_named_field_access(),
        /// A local-slot read.
        LoadLocal => |op| op.class() == Class::LoadLocal,
        /// A local-slot store.
        StoreLocal => |op| op.class() == Class::StoreLocal,
        /// A store to a `var` binding.
        StoreVarBinding => |op| op.class() == Class::StoreVarBinding,
        /// A binding's temporal-dead-zone initialization.
        InitializeTdz => |op| op.class() == Class::InitializeTdz,
        /// An `arguments[i]` read.
        ArgumentGet => |op| op.class() == Class::ArgumentGet,
        /// An `arguments.length` read: the count the function's calls pass.
        ArgumentsLength => |op| op.class() == Class::ArgumentsLength,
        /// A register-to-register move.
        Move => |op| op.class() == Class::Move,
        /// An instruction that does nothing.
        Nop => |op| op.class() == Class::Nop,
        /// An unconditional jump.
        Jump => |op| op.class() == Class::Jump,
        /// A jump taken on one value's truth (`JumpIf`).
        TruthJump => |op| matches!(op.class(), Class::JumpTrue | Class::JumpFalse),
        /// A jump taken on a binary comparison (`CompareJump`).
        CompareJump => |op| op.class() == Class::JumpBinaryFalse,
        /// A binary operator of the numeric lowering: `Binary` and its Number forms (`NumericAdd`,
        /// `NumericMultiply`), whose operator `binary_operator` names.
        NumericBinary => |op| op.js_denotation() == crate::bytecode::JsDenotation::NumericBinary,
        /// A unary operator of the numeric lowering (`Unary`), whose operator `unary_operator` names.
        NumericUnary => |op| op.js_denotation() == crate::bytecode::JsDenotation::NumericUnary,
        /// A Wasm branch table (`WasmBranchTable`), which `Wasm` jump decoding reads as a `BranchTable` (`wasm_flow`).
        BranchTable => |op| op.class() == Class::WasmBranchTable,
        /// A method call through its receiver register (`CallMethod`), whose method site `Invocation::method` reads.
        MethodCall => |op| op.class() == Class::CallMethod,
        /// `NumericAdd` and `NumericMultiply`: the Number arithmetic of their own operator, which `decode_generic` reads
        /// with `Binary`'s operation.
        NumericArithmetic => |op| matches!(frame_arm(op), FrameArm::NumericArith),
        /// A string-case index over a constant table (`StringCaseIndex`), which `decode_lane` reads.
        StringCaseIndex => |op| op.is_string_case_index(),
    }
}

/// Whether the record of `op` carries an operand feedback byte (`operand_feedback`): the loop arms that read
/// one (`frame_arm`, the one opcode-to-arm map): the generic and numeric arithmetic, the element accesses and the
/// named field stores, whose byte holds the kinds of the value they store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn records_operand_feedback(op: Op) -> bool {
    matches!(
        frame_arm(op),
        FrameArm::Binary
            | FrameArm::NumericArith
            | FrameArm::GetIndex
            | FrameArm::SetIndex
            | FrameArm::FieldStore
    )
}

/// Whether the rows of `op` complete Number steps past int32 themselves (a double, an int32 overflow, a `% 0`), so its
/// feedback byte notes their operands where they complete (`operand_feedback::note_unless_int32`): the arithmetic arms of
/// `records_operand_feedback`, whose element arms note element kinds instead.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub const fn records_number_operands(op: Op) -> bool {
    matches!(frame_arm(op), FrameArm::Binary | FrameArm::NumericArith)
}

/// The staged operation a record decodes to, with no constants or sites resolved: what a tier's
/// analysis asks of a record instead of naming its opcode (`Operation::decode`).
#[inline]
pub fn decoded(
    instruction: impl std::borrow::Borrow<WideInstruction>,
) -> Option<Operation<(), ()>> {
    decode_record(*instruction.borrow())
}

/// Dynamic analysis has one decoder regardless of the caller's borrow or
/// crate. Stencils know the opcode and can erase the other families.
#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline(never))]
fn decode_record(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::decode(instruction, DecodeContext::EMPTY)
}

/// The staged operation a record performs, whatever completion its result flags ask (a result
/// that also returns from the frame or writes `this`): what an analysis asks of a record when the
/// question is the operation, not how the frame completes. `decoded` declines a flagged record,
/// whose row a tier makes through its completion.
#[inline]
pub fn performed(
    instruction: impl std::borrow::Borrow<WideInstruction>,
) -> Option<Operation<(), ()>> {
    let instruction = *instruction.borrow();
    let plain = if instruction.op().field_layout(InstructionField::A) == FieldLayout::ResultRegister
    {
        WideInstruction::new(
            instruction.op(),
            instruction.a() & REGISTER_MASK,
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        )
    } else {
        instruction
    };
    decoded(plain)
}

/// An instruction that runs another function's body: a call of any form, a method call, or a construction. A
/// compiled unit that holds one may cross into another body where it does not inline it.
pub fn enters_body(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Call)
        || means(instruction, Meaning::MethodCall)
        || means(instruction, Meaning::Construct)
}
