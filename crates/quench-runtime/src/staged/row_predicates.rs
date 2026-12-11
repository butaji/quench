//! Predicates over an opcode's row: Number operators, Wasm record forms, and the shapes a
//! fused record admits.

use super::*;

/// Whether `op` is a Number operator row: a binary or unary operator over Numbers
/// (`JsDenotation::NumericBinary`, `NumericUnary`). Its double result may stay raw (`FUSED_RAW`),
/// and it is the reader such a result feeds: a raw result is only read as a Number.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: tests the numeric denotation of the opcode itself, deciding which rows keep a raw double result.
// Delete by: a numeric result fact on the staged row (staged/meaning.rs) should replace the denotation test at the call sites.
#[inline]
pub const fn number_operator(op: Op) -> bool {
    matches!(
        op.js_denotation(),
        crate::bytecode::JsDenotation::NumericBinary | crate::bytecode::JsDenotation::NumericUnary
    )
}

/// Whether `op` is a conditional jump whose row answers its control edge from a comparison of
/// two operands (`Operation::CompareJump`): a jump the lane runs as its generated row.
#[inline]
pub const fn compare_jump(op: Op) -> bool {
    matches!(op, Op::JumpBinaryFalse)
}

/// Whether `op` is a Wasm i32 conditional jump or fused add-and-jump (`Operation::WasmJump`): a
/// jump the lane runs as its generated row.
#[inline]
pub const fn wasm_i32_jump(op: Op) -> bool {
    matches!(op.staged(), Some(Decoder::WasmJump))
}

/// Whether `op` is a Wasm branch table (`Operation::BranchTable`): a jump the lane runs as its
/// generated row, whose edge is the entry its index picks (`Edge::Entry`).
#[inline]
pub const fn wasm_branch_table(op: Op) -> bool {
    matches!(op, Op::WasmBranchTable)
}

/// The Wasm record forms module validation checks against the module's declarations, one per
/// record meaning (`vm::program_store`'s admission of a module's functions).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WasmRecordCheck {
    /// A function reference (`ref.func`), which names a declared signature.
    RefFunc,
    /// An indirect call target, which names a type signature.
    IndirectTarget,
    /// A GC descriptor read (`ref.get_desc`), which names a descriptor type.
    RefGetDesc,
    /// An array segment construction (`array.new_data`, `array.new_elem`).
    ArraySegment,
    /// An array construction (`array.new`, its defaulted and fixed forms).
    ArrayNew,
    /// A descriptor test or cast, which names a reference target's descriptor.
    DescriptorReference,
    /// A reference test or cast, which names a reference target's reference type.
    ReferenceTest,
    /// Any other record: nothing module validation checks.
    Other,
}

/// The validation form of `op` (`WasmRecordCheck`): the Wasm GC and reference records whose
/// immediate and registers the module's declarations must admit.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: lists the Wasm opcodes that need a record check and chooses each validation form by hand.
// Delete by: the staged row should carry its record check form from decode (staged/decode.rs), with declarations proven at publish.
pub(crate) const fn wasm_record_check(op: Op) -> WasmRecordCheck {
    match op {
        Op::WasmRefFunc => WasmRecordCheck::RefFunc,
        Op::WasmIndirectTarget => WasmRecordCheck::IndirectTarget,
        Op::WasmRefGetDesc => WasmRecordCheck::RefGetDesc,
        Op::WasmArrayNewData | Op::WasmArrayNewElem => WasmRecordCheck::ArraySegment,
        Op::WasmArrayNew | Op::WasmArrayNewDefault | Op::WasmArrayNewFixed => {
            WasmRecordCheck::ArrayNew
        }
        Op::WasmDescriptorTest | Op::WasmDescriptorCast => WasmRecordCheck::DescriptorReference,
        Op::WasmRefTest | Op::WasmRefCast => WasmRecordCheck::ReferenceTest,
        _ => WasmRecordCheck::Other,
    }
}

/// Whether `op` builds a defaulted Wasm array (`array.new_default`), whose element type must be
/// defaultable.
#[inline]
pub(crate) const fn wasm_array_new_defaulted(op: Op) -> bool {
    matches!(
        wasm_gc::GcStep::of(op),
        Some(wasm_gc::GcStep::ArrayNew {
            construction: wasm_gc::ArrayConstruction::Default
        })
    )
}

/// Whether `op` builds a fixed-length Wasm array (`array.new_fixed`), whose elements are a
/// register window of the function.
#[inline]
pub(crate) const fn wasm_array_new_fixed(op: Op) -> bool {
    matches!(
        wasm_gc::GcStep::of(op),
        Some(wasm_gc::GcStep::ArrayNew {
            construction: wasm_gc::ArrayConstruction::Fixed
        })
    )
}

/// Whether `instruction` makes a constant array (`Allocation::ConstArray`), which a superinstruction
/// fuses at its head.
#[inline]
pub(crate) fn makes_const_array(instruction: WideInstruction) -> bool {
    matches!(
        Allocation::decode(instruction, &[]),
        Some((_, Allocation::ConstArray { .. }))
    )
}

/// Whether `instruction` makes an object of two fields (`Allocation::ObjectPair`), which a
/// superinstruction fuses at its tail.
#[inline]
pub(crate) fn makes_object_pair(instruction: WideInstruction) -> bool {
    matches!(
        Allocation::decode(instruction, &[]),
        Some((_, Allocation::ObjectPair { .. }))
    )
}

/// Whether `op` is a generic binary operation (`Binary`), the record a fused pair is built from.
#[inline]
pub const fn binary(op: Op) -> bool {
    matches!(op, Op::Binary)
}

/// Whether `op` is a conditional jump on a truthy or falsy value (`JumpTrue`, `JumpFalse`) or on a
/// comparison (`JumpBinaryFalse`): the guards a function's census counts.
#[inline]
pub(crate) const fn conditional_jump(op: Op) -> bool {
    op.traits().has(Traits::CONDITIONAL_JUMP)
}

/// Whether `op` is a conditional test a backward jump may run in its target's place
/// (`FUSED_TARGET`): a truthiness jump, or a comparison jump (`JumpBinaryFalse`, whose
/// comparison may be the nullish test of `x == null`). Wasm jumps are not admitted.
pub(crate) const fn jump_target_test(op: Op) -> bool {
    conditional_jump(op)
}

/// Whether `op` reads a variable's value into a register (a plain local or a capture read), the prefix
/// a back edge's target run may begin with (`FUSED_TARGET_PREFIX_ROWS`).
#[inline]
pub(crate) const fn reads_variable(op: Op) -> bool {
    op.traits().has(Traits::READS_VARIABLE)
}

/// Whether `op` may begin a back edge's target run (`FUSED_TARGET`): a variable read the test after it
/// reads, or an update the test after it reads (`increments`).
pub(crate) const fn target_prefix(op: Op) -> bool {
    reads_variable(op) || increments(op)
}

/// The conditional tests `FUSED_TARGET` instantiates a fused back edge for. `fuse_target_backedges`
/// matches a target record's handler against each one's row; a target outside the list keeps its own row.
/// Each entry passes `jump_target_test` (checked at compile time below).
pub const FUSED_TARGET_ROWS: [u16; 3] = [
    Op::JumpFalse as u16,
    Op::JumpTrue as u16,
    Op::JumpBinaryFalse as u16,
];

const _: () = {
    let mut k = 0;
    while k < FUSED_TARGET_ROWS.len() {
        assert!(
            jump_target_test(row_op(FUSED_TARGET_ROWS[k])),
            "a FUSED_TARGET_ROWS entry is not a conditional test"
        );
        k += 1;
    }
};
