//! Opcode selection and the runtime entry points for a whole operation family.
use crate::staged::op_kind::KindGroup;
use super::*;
use crate::staged::Arenas;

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

/// The part of `step` opcode `op`'s row reaches.
pub const fn row_step(op: Op) -> RowStep {
    match op.staged() {
        Some(Decoder::Flow) => RowStep::Flow,
        Some(Decoder::Local) => RowStep::Local,
        Some(Decoder::Names) | Some(Decoder::Proved) => RowStep::Names,
        Some(Decoder::Property) => match op {
            Op::Delete | Op::DeleteStrict => RowStep::Keyed,
            _ => RowStep::Property,
        },
        Some(Decoder::Element) => RowStep::Keyed,
        Some(decoder) => decoder_row_step(op, decoder),
        None => RowStep::Full,
    }
}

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

/// `row_step` of a literal-decoded opcode: a superinstruction's pair also runs its `Binary` parts, the
/// whole of `step`'s.
const fn literal_row_step(op: Op) -> RowStep {
    if super::super_const_array_family(op) {
        RowStep::Full
    } else {
        RowStep::Literal
    }
}

/// `step` of a literal row (`RowStep::Literal`): an allocation or an array element definition over the
/// frame's allocation capability; any other operation is unresolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_literal<S: ArenaStage, F: AllocationFrame<S>>(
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

/// `row_step` of a generic-decoded opcode.
const fn generic_row_step(op: Op) -> RowStep {
    match op {
        // `IntCaseIndex` decodes to a Number operation (`NumberOperation::IntCase`), which the generic step does not run.
        Op::IntCaseIndex => RowStep::Number,
        _ if super::computes_unary(op) || super::computes_arithmetic(op) => RowStep::Arith,
        _ => RowStep::Generic,
    }
}

/// `row_step` of a lane-decoded opcode.
const fn lane_row_step(op: Op) -> RowStep {
    match op {
        Op::TierPrologue | Op::BodyEntry => RowStep::Entry,
        _ => RowStep::Full,
    }
}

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

/// `step_keyed` of an element row (`Decoder::Element`): the element capability (`ElementFrame`) alone, which a
/// frame holding no host steps answers.
#[inline(always)]
pub fn step_element<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    super::element_rows::step_of::<super::op_kind::Any_, S, F>(stage, frame, operation)
}

kind_group!(WasmJumps_ = super::op_kind::kind_types::WasmJump_, super::op_kind::kind_types::BranchTable_);

/// `step` of a Wasm i32 jump row (`RowStep::WasmJump`).
#[inline(always)]
fn step_wasm_jump_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::WasmJump(jump) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::WasmJump_,
            super::wasm_jump::step(stage, frame, jump)
        ),
        Operation::BranchTable(table) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::BranchTable_,
            super::wasm_jump::branch_table(stage, frame, table)
        ),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } |
        Operation::Unary { .. } | Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::GetField { .. } |
        Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => excluded_arm!(
            KIND,
            &[super::op_kind::WASM_JUMP, super::op_kind::BRANCH_TABLE],
            Step::Unresolved
        ),
    }
}

// An opcode fixes the family but can still decode to several operation kinds.
// Share each body per stage and frame at opt-level 0. Optimized builds inline
// it so a known operation can fold away the remaining dispatch.
macro_rules! family_steps {
    ($($entry:ident: $frame:ident => $step:ident),+ $(,)?) => {$(
        #[doc = concat!("Run `", stringify!($step), "` for any operation kind.")]
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub fn $entry<S: NumericStage + ArenaStage, F: $frame<S>>(
            stage: &mut S,
            frame: &mut F,
            operation: Operation<S::Word, S::Proof>,
        ) -> Step<S::Word, F::Control> {
            $step::<super::op_kind::Any_, S, F>(stage, frame, operation)
        }
    )+};
}

use super::rows::{
    step_flow_of, step_generic_of, step_keyed_of, step_local_of, step_names_of, step_property_of,
    step_value_of,
};

family_steps! {
    step_flow: NumericFrame => step_flow_of,
    step_local: NumericFrame => step_local_of,
    step_number: ArithFrame => step_number_of,
    step_value: NumericFrame => step_value_of,
    step_names: NumericFrame => step_names_of,
    step_property: NumericFrame => step_property_of,
    step_keyed: NumericFrame => step_keyed_of,
    step_generic: NumericFrame => step_generic_of,
    step_arith: ArithFrame => step_arith_of,
    step_wasm_jump: NumericFrame => step_wasm_jump_of,
}

/// Concrete Wasm rows accept one operation variant apiece.
macro_rules! wasm_steps {
    ($($entry:ident: $variant:ident => $module:ident),+ $(,)?) => {$(
        #[doc = concat!("Run a `", stringify!($variant), "` row on the concrete stage.")]
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        pub fn $entry<F: WasmFrame<Concrete<Arenas>>>(
            stage: &mut Concrete<Arenas>,
            frame: &mut F,
            operation: Operation<u64, ()>,
        ) -> Step<u64, F::Control> {
            match operation {
                Operation::$variant(operation) => super::$module::step(stage, frame, operation),
                _ => Step::Unresolved,
            }
        }
    )+};
}

wasm_steps! {
    step_wasm_int: WasmInt => wasm_int,
    step_wasm_float: WasmFloat => wasm_float,
    step_wasm_state: WasmState => wasm_state,
    step_wasm_access: WasmAccess => wasm_access,
    step_wasm_vector: WasmVector => wasm_simd,
}
