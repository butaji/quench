//! The facts of a record's staged row that a projection plans by: the one place a tier learns what a record
//! is. A projection (b-jit, u-jit, AOT, the lane planner) reads these fields; it never classifies an opcode
//! itself, because the classifiers (`meaning*`) are private to `staged`. Every field is derived from the staged
//! decode and the catalog's meanings, once, here.
//!
//! The fields are plain data so a planner's decision is a lookup over them. Building one is pure and
//! `#[inline]`, so a field nobody reads costs nothing where it inlines.

use super::meaning;
use super::meaning_facts;
use super::meaning_residual;
use super::{NumberOperation, Operation};
use crate::bytecode::WideInstruction;
use crate::vm::operations::equality_operator;

pub use super::CallForm;

/// The register a staged row reads, by its role in the record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reads {
    /// No register (`void`).
    #[default]
    None,
    /// The register `b` of a unary operation or a coercibility check.
    B,
    /// A binary operation's left operand, its `b` register where the operand is one.
    Left,
}

/// What a record's row is, as a projection plans by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowFacts {
    /// The call form of a call-family record (`CallForm::of`): plain, known, spread, construction, `super(...)`.
    pub call: Option<CallForm>,
    /// A plain call through a callee register and a window.
    pub plain_call: bool,
    /// A construction, plain or `super(...)`, as the decode reads it.
    pub construct: bool,
    /// A construction record by its opcode's catalog row, eval-flag forms included.
    pub construct_record: bool,
    /// A method call (the catalog's `MethodCall` meaning).
    pub method_call: bool,
    /// A comparison jump by the catalog's meaning (`CompareJump`, `JumpBinaryFalse`).
    pub compare_jump: bool,
    /// A record whose plain decode is the comparison-jump operation.
    pub compare_jump_operation: bool,
    /// A binary operator record by the catalog's `Binary` meaning.
    pub binary_meaning: bool,
    /// A binary operator record of an equality (`==`, `!=`, `===`, `!==`), which compares its operands as words.
    pub compares_words: bool,
    /// The register a staged row of this record reads (`Reads`).
    pub reads: Reads,
    /// An equality or binary operation by the staged decode (a completing record by its meaning).
    pub binary: bool,
    /// A binary operation of the arithmetic family (`binary`, plus Number operations of the numeric lowering).
    pub binary_arithmetic: bool,
    /// A binary operation of the numeric lowering (the catalog's numeric-binary denotation).
    pub numeric_binary: bool,
    /// A unary operation by the staged decode.
    pub unary: bool,
    /// A unary operation of the numeric lowering.
    pub numeric_unary: bool,
    /// A read of a binding by name.
    pub load_name: bool,
    /// A read of a binding by name with no receiver.
    pub receiverless_load_name: bool,
    /// A read of `this`.
    pub load_this: bool,
    /// A load of a constant by its opcode's catalog row.
    pub load_constant: bool,
    /// A return record by its opcode's catalog row.
    pub return_record: bool,
    /// A read of a named field (`GetField`).
    pub get_field: bool,
}

impl RowFacts {
    /// The facts of `instruction`'s row.
    #[inline]
    pub fn of(instruction: WideInstruction) -> Self {
        let call = CallForm::of(instruction);
        let binary_meaning = meaning_facts::is_binary_instruction(instruction);
        Self {
            call,
            plain_call: call == Some(CallForm::Plain),
            construct: matches!(call, Some(CallForm::Construct | CallForm::Super)),
            construct_record: meaning_residual::is_construct_opcode(instruction),
            method_call: meaning_residual::is_method_call_opcode(instruction),
            compare_jump: meaning_facts::is_compare_jump(instruction),
            compare_jump_operation: meaning::is_jump_binary_false(instruction),
            binary_meaning,
            compares_words: binary_meaning
                && (equality_operator(instruction.binary_operator()).is_some()
                    || matches!(
                        instruction.binary_operator(),
                        crate::vm::operations::BINARY_OP_VALUE_EQUAL
                            | crate::vm::operations::BINARY_OP_VALUE_NOT_EQUAL
                    )),
            reads: reads_of(instruction),
            binary: meaning::is_binary(instruction),
            binary_arithmetic: meaning::is_binary_arithmetic(instruction),
            numeric_binary: meaning::is_numeric_binary(instruction),
            unary: meaning::is_unary(instruction),
            numeric_unary: meaning::is_numeric_unary(instruction),
            load_name: meaning_facts::is_load_name(instruction),
            receiverless_load_name: meaning_facts::is_receiverless_load_name(instruction),
            load_this: meaning::is_load_this(instruction),
            load_constant: meaning_residual::is_load_const_opcode(instruction),
            return_record: instruction.op().is_return(),
            get_field: meaning::is_get_field(instruction),
        }
    }
}

/// The register the staged operation `instruction` performs reads (`Reads`): none for `void`, `b` for a unary
/// operation or a coercibility check, and a binary's left operand otherwise.
#[inline]
fn reads_of(instruction: WideInstruction) -> Reads {
    let Some(op) = meaning::performed(instruction) else {
        return Reads::Left;
    };
    match op {
        Operation::Void { .. } => Reads::None,
        Operation::Unary { .. } | Operation::RequireObjectCoercible { .. } => Reads::B,
        _ if op
            .as_number()
            .is_some_and(|number| matches!(number.0, NumberOperation::BitwiseNot(_))) =>
        {
            Reads::B
        }
        _ => Reads::Left,
    }
}
