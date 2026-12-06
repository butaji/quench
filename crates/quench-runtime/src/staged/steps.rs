//! The staged meaning of each operation (`step`): one definition the interpreter runs with
//! `Concrete` and the tiers generate with `Emit`.
use super::*;

#[path = "steps/arith.rs"]
mod arith;
#[path = "steps/calls.rs"]
mod calls;
#[path = "steps/dispatch.rs"]
mod dispatch;
#[path = "steps/guards.rs"]
mod guards;
#[path = "steps/locals.rs"]
mod locals;
#[path = "steps/registers.rs"]
mod registers;
#[path = "steps/rows.rs"]
mod rows;
#[path = "steps/values.rs"]
mod values;

pub use arith::step_arith;
#[cfg(stencil_build)]
pub(crate) use arith::step_arith_of;
pub use dispatch::{step, step_of};
#[cfg(not(stencil_build))]
pub use rows::step_wasm_jump;
pub use rows::{
    step_flow, step_generic, step_keyed, step_local, step_names, step_number, step_property,
    step_value,
};
#[cfg(stencil_build)]
pub(crate) use rows::{
    step_flow_of, step_generic_of, step_keyed_of, step_local_of, step_names_of, step_number_of,
    step_property_of, step_value_of,
};

/// The out-of-line step shards a frame's `STEP_SHARD` picks among.
const STEP_SHARDS: u8 = 4;

/// The shard index of `out_of_line::s2`, which the match names as a constant.
const SHARD_TWO: u8 = 2;

/// `step` out of line, for a generated row whose opcode has no family step (`RowStep::Full`): one instance per
/// stage and frame type rather than the whole interpreter inlined into every such row's instance (`row_step!`).
/// The instance sits in its frame type's shard module (`NumericFrame::STEP_SHARD`): all instances of one function
/// share one codegen unit, and four lane frame instances of ~110 KB each in one unit were one thread for 74 s at
/// the end of a hot numeric edit.
#[inline(always)]
pub fn step_out_of_line<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let shard: fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> = const {
        match F::STEP_SHARD % STEP_SHARDS {
            0 => out_of_line::s0::step,
            1 => out_of_line::s1::step,
            SHARD_TWO => out_of_line::s2::step,
            _ => out_of_line::s3::step,
        }
    };
    shard(stage, frame, operation)
}

mod out_of_line {
    use super::*;
    macro_rules! shards { ($($shard:ident)*) => { $(pub(super) mod $shard {
        use super::*;
        #[inline(never)]
        pub(in super::super) fn step<S: NumericStage, F: NumericFrame<S>>(stage: &mut S, frame: &mut F, operation: Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
            super::super::step(stage, frame, operation)
        }
    })* }; }
    shards!(s0 s1 s2 s3);
}

/// The part of `step` a row of one opcode can reach (`row_step`): a tier instantiating one handler
/// per opcode compiles only that part, chosen by an `if const` on the opcode, rather than every
/// family of `step` in every instantiation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowStep {
    /// Jumps, register moves and constants (`Decoder::Flow`).
    Flow,
    /// Plain local reads and writes (`Decoder::Local`).
    Local,
    /// The numeric operations (`NumberOperation`).
    Number,
    /// `this`, coercibility, `!` and `typeof` index.
    Value,
    /// The environment, global, capture and iteration operations (`names::step`).
    Names,
    /// Named property reads and writes.
    Property,
    /// Deletes and element accesses.
    Keyed,
    /// Comparisons, binaries, `void` and property keys (`generic::step`).
    Generic,
    /// The Wasm i32 and i64 integer operators (`Decoder::WasmInt`, `wasm_int::step`).
    WasmInt,
    /// Wasm float, float conversion and select operations (`wasm_float`).
    WasmFloat,
    /// The Wasm i32 conditional jumps and fused add-and-jump (`wasm_jump::step`).
    WasmJump,
    /// The Wasm instance's global loads and stores, and register fills (`wasm_state::step`).
    WasmState,
    /// The Wasm direct loads and stores of the function's memory (`wasm_access::step`).
    WasmMemory,
    /// The Wasm SIMD operators and byte shuffles on the lane's vector registers (`wasm_simd::step`).
    WasmVector,
    /// The activation entries of a lane's synthetic prologue records (`prologue::step`).
    Entry,
    /// A `Binary` or `Unary`: the Number operations, the generic comparisons and call-outs,
    /// `!` and the `typeof` forms (`step_arith`), not the whole of `step`.
    Arith,
    /// Any operation: the whole of `step`.
    Full,
}

#[cfg(not(stencil_build))]
/// The part of `step` opcode `op`'s row reaches.
// HAND-WRITTEN [list Delete; dispatches per opcode or row]
// Why: matches the Delete operation by name to pick a Keyed row over a Property row, outside the staged decoder.
// Delete by: the staged decoder for Property rows (staged/steps.rs) should carry the Delete flag, not a name check.
pub const fn row_step(op: Op) -> RowStep {
    match op.staged() {
        Some(Decoder::Flow) => RowStep::Flow,
        Some(Decoder::Local) => RowStep::Local,
        Some(Decoder::Names) | Some(Decoder::Proved) => RowStep::Names,
        Some(Decoder::Property) => {
            if matches!(op, Op::Delete) {
                RowStep::Keyed
            } else {
                RowStep::Property
            }
        }
        Some(Decoder::Element) => RowStep::Keyed,
        Some(decoder) => decoder_row_step(op, decoder),
        None => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of the decoders past its first arms: the Wasm rows, and the generic, lane and value rows.
const fn decoder_row_step(op: Op, decoder: Decoder) -> RowStep {
    match decoder {
        Decoder::WasmInt => RowStep::WasmInt,
        Decoder::WasmFloat => RowStep::WasmFloat,
        Decoder::WasmJump => RowStep::WasmJump,
        Decoder::WasmState => RowStep::WasmState,
        Decoder::WasmMemory => RowStep::WasmMemory,
        Decoder::WasmVector => RowStep::WasmVector,
        Decoder::Generic => generic_row_step(op),
        Decoder::Lane => lane_row_step(op),
        Decoder::Value => value_row_step(op),
        _ => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a generic-decoded opcode.
// HAND-WRITTEN [list Binary; list IntCaseIndex; list NumericAdd; list NumericMultiply; list Unary; dispatches per opcode or row]
// Why: names IntCaseIndex and the arithmetic operations to route a row to the Number or Arith step by hand.
// Delete by: the staged decoder assigns the row step per operation, so this fixed list of operation names goes away.
const fn generic_row_step(op: Op) -> RowStep {
    // `IntCaseIndex` decodes to a Number operation (`NumberOperation::IntCase`), which the generic step does not run.
    if matches!(op, Op::IntCaseIndex) {
        RowStep::Number
    } else if matches!(
        op,
        Op::Unary | Op::Binary | Op::NumericAdd | Op::NumericMultiply
    ) {
        RowStep::Arith
    } else {
        RowStep::Generic
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a lane-decoded opcode.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches TierPrologue and BodyEntry by name to choose the entry step for lane rows.
// Delete by: a staged row kind for entry rows answers this instead of a match on operation names.
const fn lane_row_step(op: Op) -> RowStep {
    match op {
        Op::TierPrologue | Op::BodyEntry => RowStep::Entry,
        _ => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a value-decoded opcode.
// HAND-WRITTEN [list Unary; dispatches per opcode or row]
// Why: matches capture, increment, this and unary operations by name to pick a row step for value rows.
// Delete by: the staged decoder for Value rows should supply the step, so this name match is removed.
const fn value_row_step(op: Op) -> RowStep {
    match op {
        Op::LoadCapture | Op::StoreCapture => RowStep::Names,
        Op::IncDec | Op::ToNumeric => RowStep::Number,
        // A unary decodes to the operations the arithmetic step runs (`decode_unary`): a `typeof`
        // test or name, `!`, a Number operator or the VM's.
        Op::Unary => RowStep::Arith,
        Op::LoadThis | Op::LoadCallee | Op::RequireObjectCoercible | Op::RequireIteratorResult => {
            RowStep::Value
        }
        _ => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `step` of a Wasm integer row (`RowStep::WasmInt`) on the interpreter's stage and frame; any
/// other operation is unresolved.
#[inline(always)]
// HAND-WRITTEN [dispatches per opcode or row]
// Why: unwraps the WasmInt operation to route it to the integer Wasm step, a per-row dispatch.
// Delete by: a staged row for Wasm integer operations, run through the staged step, replaces this unwrap.
pub fn step_wasm_int<F: WasmFrame<Concrete>>(
    stage: &mut Concrete,
    frame: &mut F,
    operation: Operation<u64, ()>,
) -> Step<u64, F::Control> {
    match operation {
        Operation::WasmInt(operation) => super::wasm_int::step(stage, frame, operation),
        _ => Step::Unresolved,
    }
}

#[cfg(not(stencil_build))]
/// `step` of a Wasm float row (`RowStep::WasmFloat`) on the interpreter's stage and frame; any
/// other operation is unresolved.
#[inline(always)]
// HAND-WRITTEN [dispatches per opcode or row]
// Why: unwraps the WasmFloat operation to route it to the float Wasm step, a per-row dispatch.
// Delete by: a staged row for Wasm float operations, run through the staged step, replaces this unwrap.
pub fn step_wasm_float<F: WasmFrame<Concrete>>(
    stage: &mut Concrete,
    frame: &mut F,
    operation: Operation<u64, ()>,
) -> Step<u64, F::Control> {
    match operation {
        Operation::WasmFloat(operation) => super::wasm_float::step(stage, frame, operation),
        _ => Step::Unresolved,
    }
}

#[cfg(not(stencil_build))]
/// `step` of an instance-state row (`RowStep::WasmState`) on the interpreter's stage and frame.
#[inline(always)]
// HAND-WRITTEN [dispatches per opcode or row]
// Why: unwraps the WasmState operation to route it to the instance-state Wasm step, a per-row dispatch.
// Delete by: a staged row for Wasm instance state, run through the staged step, replaces this unwrap.
pub fn step_wasm_state<F: WasmFrame<Concrete>>(
    stage: &mut Concrete,
    frame: &mut F,
    operation: Operation<u64, ()>,
) -> Step<u64, F::Control> {
    match operation {
        Operation::WasmState(operation) => super::wasm_state::step(stage, frame, operation),
        _ => Step::Unresolved,
    }
}

#[cfg(not(stencil_build))]
/// `step` of a direct memory row (`RowStep::WasmMemory`) on the interpreter's stage and frame.
#[inline(always)]
// HAND-WRITTEN [dispatches per opcode or row]
// Why: unwraps the WasmAccess operation to route it to the direct memory step, a per-row dispatch.
// Delete by: a staged row for Wasm direct memory, run through the staged step, replaces this unwrap.
pub fn step_wasm_access<F: WasmFrame<Concrete>>(
    stage: &mut Concrete,
    frame: &mut F,
    operation: Operation<u64, ()>,
) -> Step<u64, F::Control> {
    match operation {
        Operation::WasmAccess(operation) => super::wasm_access::step(stage, frame, operation),
        _ => Step::Unresolved,
    }
}

#[cfg(not(stencil_build))]
/// `step` of a Wasm vector row (`RowStep::WasmVector`) on the interpreter's stage and frame; any
/// other operation is unresolved.
#[inline(always)]
// HAND-WRITTEN [dispatches per opcode or row]
// Why: unwraps the WasmVector operation to route it to the vector step, a per-row dispatch.
// Delete by: a staged row for Wasm vector operations, run through the staged step, replaces this unwrap.
pub fn step_wasm_vector<F: WasmFrame<Concrete>>(
    stage: &mut Concrete,
    frame: &mut F,
    operation: Operation<u64, ()>,
) -> Step<u64, F::Control> {
    match operation {
        Operation::WasmVector(operation) => super::wasm_simd::step(stage, frame, operation),
        _ => Step::Unresolved,
    }
}
