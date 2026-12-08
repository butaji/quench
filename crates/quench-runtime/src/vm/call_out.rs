//! The VM operations staged rows call out for (`staged::CallOut`), and the interpreter's frame
//! that runs those rows in place. The lane's helper (`dispatch_fast::vm_operation_step`) runs the
//! same row on that frame over its own registers (`Vm::call_out_row`), so every tier shares the one
//! definition.

mod access_steps;
mod binding_steps;
mod getter_reads;
mod host_frame;
pub(super) use host_frame::*;
pub use host_frame::HostRegisters;

use super::*;
use crate::bytecode::{FieldLookup, Operand, Register, WideInstruction};
use crate::staged::{
    CallOut, Concrete, Constant, Edge, EnvironmentFrame, Frame, GlobalFrame, NoPlans, NumericFrame,
    OperandValues, Operation, PropertyFrame, Protocol, Step,
};

/// `result`'s value, or `None` with its error kept in `raised`: how a VM frame's row (`HostFrame`,
/// `InterpreterFrame`) answers a VM check that may raise, which the row's runner then throws.
#[inline(always)]
pub(super) fn stash_raise<T>(
    raised: &mut Option<JsError>,
    result: Result<T, JsError>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            *raised = Some(error);
            None
        }
    }
}

/// What the global-name rows did in a test: the call-outs that ran, and the direct global stores
/// and typeofs the lane specializer emitted instead of one.
#[cfg(any(test, feature = "test-support"))]
pub mod counts {
    use std::cell::Cell;

    thread_local! {
        pub static GLOBAL_CALL_OUTS: Cell<usize> = const { Cell::new(0) };
        pub static DIRECT_GLOBAL_STORES: Cell<usize> = const { Cell::new(0) };
        /// The receivers whose run of constant field defines was skipped as already held.
        pub static CONSTANT_FIELD_SKIPS: Cell<usize> = const { Cell::new(0) };
    }

    #[quench_macros::test_visible]
    pub(crate) fn bump(counter: &'static std::thread::LocalKey<Cell<usize>>) {
        counter.with(|count| count.set(count.get() + 1));
    }

    #[quench_macros::test_visible]
    pub(crate) fn take(counter: &'static std::thread::LocalKey<Cell<usize>>) -> usize {
        counter.with(|count| count.replace(0))
    }
}

/// What a named or indexed read produced: its value, or the activation its getter pushed, which the
/// read's destination takes when that activation returns.
pub(super) enum Loaded {
    Value(Value),
    Pushed(StepResult),
}

/// Where a call-out runs: the owner of the running activation's variables and registers, the
/// function whose code holds the instruction (the strictness a refusal throws by), and the PC
/// after its instruction, which the binding rules of a name read for their error site.
#[derive(Clone, Copy)]
pub struct CallSite {
    pub owner: VarOwner,
    pub function: u32,
    pub resume: usize,
}

impl Vm {
    /// The VM's operation `operation` at `site` of its operand values (`CallOut::operands`): the
    /// value it defines, if any. A for-in step defines `Value::DELETED` once no key is left.
    pub fn call_out(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        operands: OperandValues<Value>,
    ) -> Result<Option<Value>, JsError> {
        let OperandValues {
            fixed: [first, second],
            list,
        } = operands;
        #[cfg(any(test, feature = "test-support"))]
        if matches!(
            operation,
            CallOut::GlobalWrite { .. } | CallOut::GlobalTypeof { .. }
        ) {
            counts::bump(&counts::GLOBAL_CALL_OUTS);
        }
        self.call_out_step(p, site, operation, (first, second), &list)
    }

    /// `call_out`'s route by operation family: a property read or for-in step, a store, a call's
    /// protocol step, else the conversions, operators and names (`operand_step`).
    fn call_out_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        (first, second): (Option<Value>, Option<Value>),
        list: &[Value],
    ) -> Result<Option<Value>, JsError> {
        let operand = second.unwrap_or(Value::UNDEFINED);
        match operation {
            CallOut::LoadField { .. } | CallOut::LoadElement { .. } => {
                self.frame_read_step(p, site, operation, first, operand)
            }
            CallOut::EnumeratedGet { .. }
            | CallOut::Accessor { .. }
            | CallOut::ForInNext { .. } => self.read_step(p, operation, first, operand),
            CallOut::StoreField { .. } | CallOut::StoreElement { .. } => {
                self.store_step(p, site, operation, first, operand, list)
            }
            CallOut::Protocol { .. } | CallOut::Spread { .. } | CallOut::SuperCall { .. } => {
                self.call_step(p, site, operation, (first, second), list)
            }
            _ => self.operand_step(p, site, operation, first, operand),
        }
    }

    /// The conversion and operator steps of `call_out` over its operand, else the name steps.
    fn operand_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        first: Option<Value>,
        operand: Value,
    ) -> Result<Option<Value>, JsError> {
        match operation {
            CallOut::PropertyKey { .. } => self.to_property_key(p, operand).map(Some),
            CallOut::Equality { .. }
            | CallOut::Binary { .. }
            | CallOut::Delete { .. }
            | CallOut::Decide { .. }
            | CallOut::DecideOperand { .. } => {
                self.operator_step(p, site, operation, (first, operand))
            }
            _ => self.name_step(p, site, operation, first),
        }
    }

    /// The protocol, rest view, spread and super call steps of `call_out`.
    fn call_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        (first, second): (Option<Value>, Option<Value>),
        list: &[Value],
    ) -> Result<Option<Value>, JsError> {
        match operation {
            CallOut::Protocol {
                step: Protocol::RestView { get, fixed, rest },
                ..
            } => self
                .rest_view_step(
                    p,
                    site,
                    (get, fixed, rest),
                    first,
                    second.unwrap_or(Value::UNDEFINED),
                )
                .map(Some),
            CallOut::Protocol { step, .. } => self.protocol_step(p, site, step, first, second),
            CallOut::Spread { passing, .. } => self
                .spread_call(p, site, passing, [first, second], list)
                .map(Some),
            CallOut::SuperCall { passing, .. } => {
                self.super_call(p, passing, first, list).map(Some)
            }
            _ => unreachable!("{operation:?} is no call step"),
        }
    }

    /// The value of a call-out's operand `operand` read by `owner`: a register of the owner, a program constant,
    /// or the field or local the owner's frame names (`resolve_operand`).
    pub(super) fn call_out_operand(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        operand: Operand,
    ) -> Result<Value, JsError> {
        match operand.kind() {
            Some(crate::bytecode::OperandKind::Register) => {
                Ok(self.owner_register(owner, operand.payload()))
            }
            Some(crate::bytecode::OperandKind::Constant) => Ok(self
                .active_constant(usize::from(operand.payload()))
                .expect("a call-out's constant is in its program")),
            _ => {
                let frame = self
                    .owner_frame(owner)
                    .expect("a call-out's field or local names its frame");
                self.resolve_operand(p, frame, operand)
            }
        }
    }

    /// `++` (or `--`) of `input`: the Number step, else ToNumeric and the step of the converted value
    /// (its BigInt update). The value the update defines.
    /// The numeric update `update` of `value` (`Frame::general_update`): ToNumeric, or the `++`/`--` step.
    pub(super) fn numeric_update_of(
        &mut self,
        p: &ResidualProgram,
        update: crate::staged::NumericUpdate,
        value: Value,
    ) -> Result<Value, JsError> {
        match update {
            crate::staged::NumericUpdate::ToNumeric => self.to_numeric(p, value),
            crate::staged::NumericUpdate::Step { decrement } => self.inc_dec_value(p, value, decrement),
        }
    }

    pub(super) fn inc_dec_value(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        is_decrement: bool,
    ) -> Result<Value, JsError> {
        match super::dispatch::number_increment(input, is_decrement) {
            Some(value) => {
                self.note_int_update(input, value);
                Ok(value)
            }
            None => {
                let numeric = self.to_numeric(p, input)?;
                match super::dispatch::number_increment(numeric, is_decrement) {
                    Some(value) => Ok(value),
                    None => self.numeric_update(p, numeric, is_decrement),
                }
            }
        }
    }

    /// Notes an update of `input` to `value`: an int32 stepped past the int32 range retires the
    /// views' speculative int32 kinds before the double is written (`dispatch_fast::int_kinds`).
    #[inline(always)]
    pub(super) fn note_int_update(&self, input: Value, value: Value) {
        if input.as_int().is_some() && value.as_int().is_none() {
            self.retire_int_speculation();
        }
    }

    /// Retires every view's speculative int32 kinds, once per thread (`dispatch_fast::int_kinds`):
    /// an update overflowed one, or native code ran an activation the lane goes on in
    /// (`int_kinds::retire_after_native`).
    #[cold]
    #[inline(never)]
    pub fn retire_int_speculation(&self) {
        if crate::vm::engine_calls::note_int_speculation_retired() {
            self.programs.retire_int_speculation();
        }
    }

    /// The operator steps of `call_out` over the operands `(left, right)`: equality, a binary
    /// operator, a delete and a branch decision.
    fn operator_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        (left, right): (Option<Value>, Value),
    ) -> Result<Option<Value>, JsError> {
        let left = left.expect("an operator names its left operand");
        match operation {
            CallOut::Equality {
                strict, negated, ..
            } => {
                let equal = if strict {
                    self.strict_equal(left, right)
                } else {
                    self.equal(p, left, right)?
                };
                Ok(Some(Value::boolean(equal != negated)))
            }
            CallOut::Binary { operator, .. } => self.binary(p, operator, left, right).map(Some),
            CallOut::Delete { strict, .. } => {
                let strict = strict || p.function(site.function as usize).strict;
                self.delete_reference_property_mode(p, left, right, strict)
                    .map(Some)
            }
            CallOut::Decide { operator, .. } => self
                .binary_truthy(p, operator, left, right)
                .map(|holds| Some(Value::boolean(holds))),
            // ToBoolean of the general `Binary` result, which a constant operand's comparison takes as its decision.
            CallOut::DecideOperand { operator, .. } => {
                let value = self.binary(p, operator, left, right)?;
                Ok(Some(Value::boolean(self.truthy(value))))
            }
            _ => unreachable!("{operation:?} is no operator step"),
        }
    }

    /// An iteration or spread `step` of its operand values, or a receiver's constant fields
    /// test: the value it defines, if any (`AppendArray` defines none).
    fn protocol_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        step: Protocol,
        array: Option<Value>,
        operand: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let source = operand.unwrap_or(Value::UNDEFINED);
        match step {
            Protocol::GetIterator
            | Protocol::ForInStart
            | Protocol::IteratorClose
            | Protocol::ConstantFieldsHeld { .. } => self.source_protocol_step(p, step, source),
            Protocol::RestView { .. } => {
                unreachable!("a rest view's step reads its activation (`rest_view_step`)")
            }
            Protocol::Literal(step) => self.literal_step(p, site, step, array, operand),
            Protocol::Class(step) => self.class_step(p, site, step, array, operand),
            Protocol::Value(step) => self.value_step(p, site, step, array, operand),
            Protocol::Owned(step) => self.owned_var_step(p, site, step, array, operand),
            Protocol::Wasm(step) => self.wasm_host_step(p, site, step, array, operand),
            Protocol::AppendArray { length, spread } => {
                self.append_array_step(p, array, length, spread, operand)
            }
        }
    }

    /// The protocol steps that read only their source value: an iterator's start or close, a for-in
    /// start, and a receiver's constant fields test.
    fn source_protocol_step(
        &mut self,
        p: &ResidualProgram,
        step: Protocol,
        source: Value,
    ) -> Result<Option<Value>, JsError> {
        match step {
            Protocol::GetIterator => self.get_iterator(p, source).map(Some),
            Protocol::ForInStart => self.for_in_start(p, source).map(Some),
            Protocol::IteratorClose => self.iterator_close(p, source).map(Some),
            Protocol::ConstantFieldsHeld { site } => Ok(Some(Value::boolean(
                self.constant_fields_held(source, site),
            ))),
            _ => unreachable!("a source protocol step reads its source alone"),
        }
    }

    /// `AppendArray` of `length` elisions, then the operand: a spread into the array, or one element.
    fn append_array_step(
        &mut self,
        p: &ResidualProgram,
        array: Option<Value>,
        length: usize,
        spread: bool,
        operand: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        let array = array.expect("AppendArray names its array");
        self.append_array_literal_holes(array, length)?;
        match operand {
            Some(value) if spread => self.spread_into_array(p, array, value)?,
            Some(value) if self.appends_in_room(array, value, length) => {}
            Some(value) => self.append_array_literal_elements(p, array, [value])?,
            None => {}
        }
        Ok(None)
    }

    /// An `AppendArray` of one element after no elisions (`holes`) made by the staged row the b-jit
    /// runs (`elements::append_in_room`): the array's capacity word proves a slot, so nothing grows.
    #[inline(always)]
    fn appends_in_room(&mut self, array: Value, value: Value, holes: usize) -> bool {
        holes == 0
            && self.heap.array_record_base().is_some_and(|records| {
                crate::staged::elements::concrete_append_in_room(records, array, value)
            })
    }

    /// The owner a call-out of `operation` made by a lane's helper runs for: the running
    /// activation where the step reads its names or locals (`CallOut::names_activation`), else
    /// the innermost frame.
    pub fn call_out_owner(&mut self, operation: CallOut) -> VarOwner {
        if operation.names_activation() {
            self.running_owner()
        } else {
            VarOwner::Frame(self.frames.len().saturating_sub(1))
        }
    }

    /// The call-out row `i` (`ToPropertyKey`, `GetIterator`, `ForInStart`, `IteratorClose`,
    /// `AppendArray`, `Delete`) at `site`, by its staged row on the interpreter's stage: the words
    /// decide a string key, and the VM makes every other step.
    pub(super) fn staged_value_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        i: WideInstruction,
    ) -> Result<(), JsError> {
        let row = Operation::<u64, ()>::decode(i, crate::staged::DecodeContext::of(p))
            .expect("a value step decodes");
        self.staged_row(p, site, row, i.op())
    }

    /// The name read `i` (`LoadName`) at `site`, by its staged row on the interpreter's stage: the
    /// interpreter proves nothing of a global, so the VM's binding rules read it.
    pub(super) fn staged_load_name(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        i: WideInstruction,
    ) -> Result<(), JsError> {
        let row = Operation::<u64, ()>::decode_load_name(i, ()).expect("a name read decodes");
        self.staged_row(p, site, row, i.op())
    }

    /// `row` on the interpreter's stage over the running frame: an error the VM raised is thrown.
    fn staged_row(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        row: Operation<u64, ()>,
        op: crate::bytecode::Op,
    ) -> Result<(), JsError> {
        self.host_row(p, site, row, OwnerRegisters)
            .map(drop)
            .map_err(|raised| raised.unwrap_or_else(|| panic!("a step left to the VM raised: {op:?}")))
    }

    /// The call-out row `instruction` of `function`, whose next record is `resume`, made in place
    /// over `registers` (a runner's own register file): its destination written through them, and
    /// the edge a decision takes. An error the VM raised is returned.
    pub fn call_out_row<R: HostRegisters>(
        &mut self,
        p: &ResidualProgram,
        (function, resume): (u32, usize),
        instruction: WideInstruction,
        registers: R,
    ) -> Result<Option<Edge>, JsError> {
        let row = Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::of(p))
            .expect("a call-out row decodes");
        let site = CallSite {
            owner: self.running_owner(),
            function,
            resume,
        };
        self.host_row(p, site, row, registers)
            .map_err(|raised| raised.expect("a call-out row left to the VM raised"))
    }

    /// `row` on the host frame over `registers`: the edge it took, if any, or what the VM raised
    /// (`None` where the row left with nothing raised).
    fn host_row<R: HostRegisters>(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        row: Operation<u64, ()>,
        registers: R,
    ) -> Result<Option<Edge>, Option<JsError>> {
        let mut frame = HostFrame {
            vm: self,
            program: p,
            site,
            registers,
            raised: None,
        };
        match crate::staged::step(&mut Concrete::new(std::ptr::null()), &mut frame, row) {
            Step::Value(_) => Ok(None),
            Step::Control(HostControl::Edge(edge)) => Ok(Some(edge)),
            Step::Control(HostControl::Suspend(_)) => unreachable!("a host row does not suspend"),
            Step::Unresolved => Err(frame.raised),
        }
    }
}
