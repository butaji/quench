//! The staged meaning of each operation (`step`): one definition the interpreter runs with
//! `Concrete` and the tiers generate with `Emit`.
use super::*;

// Each public row step is shared by all opcodes in its family. At opt-level 0
// keep that boundary so LLVM emits its body once per stage and frame type.
// Optimized projections inline it to fold the known operation.

/// The body of a dispatcher's arm. Unoptimized (`cfg(quench_unoptimized)`), each arm is a frame of
/// its own: LLVM keeps every always-inlined row's locals apart without optimization, so one frame
/// holding them all would take megabytes, and a guest call nested in a host call would overflow
/// the stack. Optimized, the arm is pasted in place.
#[cfg(quench_unoptimized)]
macro_rules! arm_frame {
    ($body:expr) => {
        (|| $body)()
    };
}
#[cfg(not(quench_unoptimized))]
macro_rules! arm_frame {
    ($body:expr) => {
        $body
    };
}

/// The arm of an operation a dispatcher for `KIND` admits (`op_kind::admits` over `kinds`): `$body`, and
/// `unreachable` for any other kind, which the match never sends it.
macro_rules! admitted_arm {
    ($KIND:ident, $kinds:expr, $body:expr) => {
        if const { super::op_kind::admits($KIND, $kinds) } {
            arm_frame!($body)
        } else {
            unreachable!()
        }
    };
}

/// The catch-all arm of a dispatcher for `KIND` (`op_kind::outside` over `kinds`): `$body` for the kinds
/// that do not run the arms `kinds` names, and `unreachable` for those that do.
macro_rules! excluded_arm {
    ($KIND:ident, $kinds:expr, $body:expr) => {
        if const { super::op_kind::outside($KIND, $kinds) } {
            arm_frame!($body)
        } else {
            unreachable!()
        }
    };
}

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

pub use arith::{step_arith, step_arith_of};
pub use dispatch::{step, step_of};
pub use guards::step_back_edge_of;
#[cfg(not(stencil_build))]
pub use rows::step_wasm_jump;
pub use rows::{
    step_element, step_flow, step_generic, step_keyed, step_local, step_names, step_number,
    step_property, step_value,
};
pub use rows::step_number_of;
#[cfg(stencil_build)]
pub(crate) use rows::{
    step_flow_of, step_generic_of, step_keyed_of, step_local_of, step_names_of, step_property_of,
    step_value_of,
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
    /// A literal's allocation or array element definition (`Decoder::Literal`, `step_literal`).
    Literal,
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
pub const fn row_step(op: Op) -> RowStep {
    match op.staged() {
        Some(Decoder::Flow) => RowStep::Flow,
        Some(Decoder::Local) => RowStep::Local,
        Some(Decoder::Names) | Some(Decoder::Proved) => RowStep::Names,
        Some(Decoder::Property) => match op {
            Op::Delete => RowStep::Keyed,
            _ => RowStep::Property,
        },
        Some(Decoder::Element) => RowStep::Keyed,
        Some(decoder) => decoder_row_step(op, decoder),
        None => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of the decoders past its first arms: the Wasm rows, then the script rows (`script_row_step`).
const fn decoder_row_step(op: Op, decoder: Decoder) -> RowStep {
    match decoder {
        Decoder::WasmInt => RowStep::WasmInt,
        Decoder::WasmFloat => RowStep::WasmFloat,
        Decoder::WasmJump => RowStep::WasmJump,
        Decoder::WasmState => RowStep::WasmState,
        Decoder::WasmMemory => RowStep::WasmMemory,
        Decoder::WasmVector => RowStep::WasmVector,
        _ => script_row_step(op, decoder),
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of the script decoders past the first arms: the generic, lane, value and literal rows.
const fn script_row_step(op: Op, decoder: Decoder) -> RowStep {
    match decoder {
        Decoder::Generic => generic_row_step(op),
        Decoder::Lane => lane_row_step(op),
        Decoder::Value => value_row_step(op),
        Decoder::Literal => literal_row_step(op),
        _ => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a literal-decoded opcode: a superinstruction's pair also runs its `Binary` parts, the
/// whole of `step`'s.
const fn literal_row_step(op: Op) -> RowStep {
    if super::super_const_array_family(op) {
        RowStep::Full
    } else {
        RowStep::Literal
    }
}

#[cfg(not(stencil_build))]
/// `step` of a literal row (`RowStep::Literal`): an allocation or an array element definition over the
/// frame's allocation capability; any other operation is unresolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_literal<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        allocate @ Operation::Allocate { .. } => {
            super::heap::allocation_step(stage, frame, allocate)
        }
        define @ Operation::DefineElement { .. } => {
            super::heap::element_define_step(stage, frame, define)
        }
        _ => Step::Unresolved,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a generic-decoded opcode.
const fn generic_row_step(op: Op) -> RowStep {
    match op {
        // `IntCaseIndex` decodes to a Number operation (`NumberOperation::IntCase`), which the generic step does not run.
        Op::IntCaseIndex => RowStep::Number,
        _ if super::computes_unary(op) || super::computes_arithmetic(op) => RowStep::Arith,
        _ => RowStep::Generic,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a lane-decoded opcode.
const fn lane_row_step(op: Op) -> RowStep {
    match op {
        Op::TierPrologue | Op::BodyEntry => RowStep::Entry,
        _ => RowStep::Full,
    }
}

#[cfg(not(stencil_build))]
/// `row_step` of a value-decoded opcode.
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
