// What `Vm::step` runs an opcode as: its one arm is the wildcard, `step_unlisted`, which runs each opcode as its
// catalog runner (`RUNNERS`, decided once per opcode by `runner_of`). `step` keeps
// `#[quench_macros::operation_semantics]`: `resolve_step_operation` (compiled.rs) selects each opcode's semantic
// from it, and the attribute takes only a `match` on the opcode, so that match holds the wildcard alone. (The
// attribute rejects match guards.) The runners, in `runner_of`'s priority order:
// - `NO_STEP` (Nop; the wide prefix `Wide` is never dispatched).
// - `REGISTER_ROW` (Move, LoadLocalPlain, StoreLocalPlain, Jump, JumpFalse, JumpTrue): `register_row_step`.
// - A call-family record (`staged::invoke::general_call_form`: Call, CallArray, CallSpread, CallForwardingArguments,
//   CallKnown, CallMethod, CallThisMethod, Construct, CallFirstChunk): its staged row, then the call's general form
//   on the frame (`call_forms.rs`, `InterpreterFrame::call_row`).
// - `SUSPENDS` (Await, Yield, YieldStar): `staged_suspend`.
// - `ROW_ONLY`: a staged row that decides its opcode on the frame alone, which never declines: GetField, GetIndex,
//   SetField, SetFieldStrict, SetIndex, Unary, JumpBinaryFalse, WasmBranchTable, IteratorCleanupPush,
//   IteratorCleanupPop, ForInNext, GetAsyncIterator, StringCaseIndex, CacheTemplateObject, LoadCachedTemplateObject,
//   ToNumeric, IncDec, Return, Throw, SetThisField, SetThisFieldStrict. A read or store its plan leaves is answered by
//   the frame's `CallOut::LoadField`, `LoadElement`, `StoreField` or `StoreElement`; a read that writes `this` stores
//   its value through `store_field_sink`. A branch table's edge is an entry (`Edge::Entry`), which `run_row` takes.
// - `ARITHMETIC_BINARY` (Binary, NumericAdd, NumericMultiply): the staged row, then the record's general `Binary` on
//   a miss (`run_row_completed`). The Number relation of `==` or `===` is that miss, which `Binary` answers.
// - `OWNER_ONLY` (LoadEnvLocal, StoreEnvLocal, StoreName): `owner_step` alone.
// - An owned step (`Op::owned_step`) whose catalog marks a row (InitializeTdz): its row first, then `owner_step` on a
//   miss; an owned step with no row: `owner_step` alone.
// - `Decoder::Literal` (`decode_literal`, run completed on the frame), the Names, Generic, Property and Value
//   call-outs (`staged_value_step`), `Decoder::Flow` (`LoadConst`, over the active program's constants), and any
//   other opcode: a Wasm step (`step_wasm`).

use super::dispatch_frame::{InterpreterFrame, RowRun};
use super::*;

mod call_forms;
mod increment;
pub(super) use increment::number_increment;

mod apply_argument_lists;
pub(in crate::vm) use apply_argument_lists::ApplyValues;
mod field_access;
mod inline_calls;
mod loop_pushes;
mod row_execution;

/// What `step_unlisted` runs an opcode as. `runner_of` decides it once per opcode, in the priority order the
/// catalog tests used to run in, and `RUNNERS` holds the result, so a step reads one table entry and matches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runner {
    /// `NO_STEP` (`Nop`, and the wide prefix `Wide`, which validated dispatch never runs): nothing to do.
    Nop,
    /// A register move, a local slot access or a jump: its staged row on the running frame (`register_row_step`).
    RegisterRow,
    /// A suspension (`Await`, `Yield`, `YieldStar`): its suspension row (`staged_suspend`).
    Suspend,
    /// A row that decides its opcode alone (`ROW_ONLY`): its staged row on the frame, which never declines.
    RowOnly,
    /// An arithmetic binary (`ARITHMETIC_BINARY`): its staged row, then the record's general `Binary` on a miss.
    RowThenGeneralBinary,
    /// A call-family record (`invoke::general_call_form`): its staged row, then the call's general form on the frame.
    Call,
    /// An owner's own step with no row first (`OWNER_ONLY`, or an owned step whose catalog marks no row): `owner_step`.
    Owner,
    /// An owned step whose staged row runs first, then the owner's own step on a miss.
    OwnedRow,
    /// A literal's allocation or element definition (`Decoder::Literal`): its row, run completed.
    Literal,
    /// A call-out row the interpreter's stage answers in place (`Decoder::Names`, `Generic`, `Property`, `Value`).
    Value,
    /// A flow row that reads the program's constants (`LoadConst`): decoded over the active program's constants,
    /// then run as its row on the frame. A flow row that decodes to another row is a Wasm step.
    Flow,
    /// Any other opcode: a Wasm step (`step_wasm`).
    Wasm,
}

/// The runner of `op`: the catalog attributes `step_unlisted` used to test one by one, in that order.
const fn runner_of(op: Op) -> Runner {
    let traits = op.traits();
    if traits.has(crate::bytecode::Traits::NO_STEP) {
        return Runner::Nop;
    }
    if traits.has(crate::bytecode::Traits::REGISTER_ROW) {
        return Runner::RegisterRow;
    }
    if crate::staged::invoke::general_call_form(op).is_some() {
        return Runner::Call;
    }
    if traits.has(crate::bytecode::Traits::SUSPENDS) {
        return Runner::Suspend;
    }
    if traits.has(crate::bytecode::Traits::ROW_ONLY) {
        return Runner::RowOnly;
    }
    if traits.has(crate::bytecode::Traits::ARITHMETIC_BINARY) {
        return Runner::RowThenGeneralBinary;
    }
    if traits.has(crate::bytecode::Traits::OWNER_ONLY) {
        return Runner::Owner;
    }
    if op.owned_step().is_some() {
        return owned_runner(op);
    }
    decoder_runner(op)
}

/// The runner of an owned step (`Op::owned_step`): its row first when the catalog has one, else the owner alone.
const fn owned_runner(op: Op) -> Runner {
    if op.staged().is_some() || op.traits().has(crate::bytecode::Traits::ROW_HANDLER) {
        Runner::OwnedRow
    } else {
        Runner::Owner
    }
}

/// The runner of an opcode no earlier attribute claims, by its staged decoder.
const fn decoder_runner(op: Op) -> Runner {
    match op.staged() {
        Some(crate::bytecode::Decoder::Literal) => Runner::Literal,
        Some(
            crate::bytecode::Decoder::Names
            | crate::bytecode::Decoder::Generic
            | crate::bytecode::Decoder::Property
            | crate::bytecode::Decoder::Value,
        ) => Runner::Value,
        Some(crate::bytecode::Decoder::Flow) => Runner::Flow,
        _ => Runner::Wasm,
    }
}

/// `runner_of` for every opcode, indexed by the opcode's catalog index.
const RUNNERS: [Runner; Op::COUNT] = {
    let mut table = [Runner::Wasm; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        table[index] = match Op::from_index(index) {
            Some(op) => runner_of(op),
            None => panic!("catalog index is below the opcode count"),
        };
        index += 1;
    }
    table
};

impl Vm {
    /// The new array of the `count` constants from `start` of `program` (a `MakeConstArray`
    /// record's immediate and element count); `None` for a range outside the program's
    /// constants.
    #[inline]
    pub fn const_array_value(
        &mut self,
        program: ProgramId,
        start: usize,
        count: usize,
    ) -> Option<Value> {
        let elements = self
            .program_state
            .programs
            .const_array(program, start, count)?;
        let prototype = self.array_prototype_for_realm(self.core.realm.globals);
        Some(self.core.heap.alloc_fresh_array(prototype, elements))
    }
}

/// Whether an async body that may suspend, which `CallPlan::settles_in_loop` leaves out, is
/// pushed in place as a settling call too: the general loop's `Await` of its frame makes the
/// continuation and returns its promise to the caller (`run_general_loop`), as
/// `call_user_maybe_async` does for a call it runs apart. The lane keeps activating only the
/// bodies that never suspend.
fn suspends_in_loop(body: &crate::bytecode::Function) -> bool {
    body.is_async
        && !body.is_generator
        && !body.is_class_constructor
        && !body.derived_constructor
        && body.suspends()
}
