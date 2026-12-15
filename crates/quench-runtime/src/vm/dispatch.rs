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
//   the frame's `field_load`, `element_load`, `field_store` or `element_store`; a read that writes `this` stores
//   its value through `store_field_sink`. A branch table's edge is an entry (`Edge::Entry`), which `run_row` takes.
// - `ARITHMETIC_BINARY` (Binary, NumericAdd, NumericMultiply): the staged row, then the record's general `Binary` on
//   a miss (`run_row_completed`). The Number relation of `==` or `===` is that miss, which `Binary` answers.
// - An owned step (`Op::owned_step`: a local, capture or name access): its staged row alone, as `ROW_ONLY`. The
//   binding rules a row leaves are the frame's `local_step`, `global_name` and `name_call`.
// - `Decoder::Literal` (`decode_literal`, run completed on the frame), the Names, Generic, Property and Value
//   call-outs (`staged_value_step`), `Decoder::Flow` (`LoadConst`, over the active program's constants), and any
//   other opcode: a Wasm step (`step_wasm`).

use super::dispatch_frame::{InterpreterFrame, RowRun};
use super::*;

mod call_forms;
pub(super) use crate::staged::numeric::number_increment;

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
    if traits.has(crate::bytecode::Traits::ROW_ONLY) || op.owned_step().is_some() {
        return Runner::RowOnly;
    }
    if traits.has(crate::bytecode::Traits::ARITHMETIC_BINARY) {
        return Runner::RowThenGeneralBinary;
    }
    decoder_runner(op)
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
        let elements = self.const_array_elements(program, start, count)?;
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        Some(self.heap.alloc_fresh_array(prototype, elements))
    }

    /// The array of the `count` constants from `start` of `program` as the lane's literal makes
    /// it (`Vm::empty_object` of the array prototype, no fresh-array form).
    pub fn const_array_object(
        &mut self,
        program: ProgramId,
        start: usize,
        count: usize,
    ) -> Option<Value> {
        let elements = self.const_array_elements(program, start, count)?;
        let object = Self::empty_object(self.proto.array);
        Some(self.heap.alloc_new_array(object, elements))
    }

    /// An owner of the run of the constant array of `count` constants from `start`. The
    /// program's holder array owns the run once it is made; each literal retains it (O(1)), and
    /// a write copies it on write (`owner_count > 1`).
    pub(in crate::vm) fn const_array_elements(
        &mut self,
        program: ProgramId,
        start: usize,
        count: usize,
    ) -> Option<crate::heap::ArrayElements> {
        if let Some(holder) = self.programs.cached_const_array(program, start, count) {
            return self.heap.retained_array_elements(holder);
        }
        let values = self.programs.constant_range(program, start, count)?;
        let elements = crate::heap::ArrayElements::from_slice(&mut self.heap.element_arena, values);
        let object = Self::empty_object(self.proto.array);
        let holder = self.heap.alloc_new_array(object, elements);
        self.programs
            .cache_const_array(program, start, count, holder);
        self.heap.retained_array_elements(holder)
    }
}

/// Whether an async body that may suspend, which `CallPlan::settles_in_loop` leaves out, is
/// pushed in place as a settling call too: the general loop's `Await` of its frame makes the
/// continuation and returns its promise to the caller (`run_general_loop`), as
/// `call_user_maybe_async` does for a call it runs apart. The lane keeps activating only the
/// bodies that never suspend.
fn suspends_in_loop(body: &crate::bytecode::Function) -> bool {
    body.kind.is_async()
        && !body.kind.is_generator()
        && !body.kind.is_class_constructor()
        && !body.kind.derived()
        && body.suspends()
}
