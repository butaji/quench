//! The VM's answers to the host steps a staged row leaves (`Operation::host_step`), and the host frame
//! that runs those rows in place. The lane's helper (`dispatch_fast::vm_operation_step`) runs the
//! same row on that frame over its own registers (`Vm::call_out_row`), so every tier shares the one
//! definition.

/// The VM's own checks and naming, which both VM frames answer in their `Frame` impls the same way: the
/// frame's `vm()` and `program` answer them, and a raise is stashed in its `raised`.
macro_rules! vm_frame_checks {
    () => {
        /// `RequireIteratorResult`'s object test: the VM's own check, which raises the iterator-result TypeError.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn object_like(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> Option<()> {
            let program = self.program;
            let result = self
                .vm()
                .require_iterator_result(program, Value::from_bits(word));
            crate::vm::call_out::stash_raise(&mut self.raised, result)
        }

        /// `RequireObjectCoercible`'s miss: the VM's own check, which raises for a `null` or `undefined` word.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn object_coercion_failed(&mut self, _stage: &mut Concrete<Arenas>, word: u64) {
            let program = self.program;
            let result = self
                .vm()
                .require_object_coercible(program, Value::from_bits(word));
            crate::vm::call_out::stash_raise(&mut self.raised, result);
        }

        /// `SetFunctionName` of `function` to the program atom `name` at cache `site`: the VM's naming.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn set_function_name(
            &mut self,
            _stage: &mut Concrete<Arenas>,
            function: u64,
            name: Atom,
            site: u16,
        ) -> Option<()> {
            let program = self.program;
            let result = self
                .vm()
                .set_function_name(program, Value::from_bits(function), (name, site));
            crate::vm::call_out::stash_raise(&mut self.raised, result)
        }
    };
}

/// The host steps both VM frames make by the VM's own definitions at their site: each reads its operands
/// through the frame's `read`, makes the step at `step_site`, and answers through the frame's `answer`.
macro_rules! vm_host_steps {
    () => {
        /// The VM's step over the running activation's locals, made for the owner the step names. A raise is
        /// stashed for the runner.
        fn local_step(
            &mut self,
            stage: &mut Concrete<Arenas>,
            step: LocalStep,
            operand: Option<Register>,
        ) -> Option<(u64, Self::Fact)> {
            let value = operand.map(|register| Value::from_bits(self.read(stage, register)));
            let site = self.step_site(step.names_activation());
            let program = self.program;
            let value = self.vm().local_step(program, site, step, value);
            self.answer(value)
        }

        /// The VM's next for-in key of the state in register `state`. A raise is stashed for the runner.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn for_in_next(
            &mut self,
            stage: &mut Concrete<Arenas>,
            state: Register,
        ) -> Option<(u64, Self::Fact)> {
            let state = Value::from_bits(self.read(stage, state));
            let program = self.program;
            let key = self.vm().for_in_next(program, state);
            self.answer(key.map(|key| Some(key.unwrap_or(Value::DELETED))))
        }

        /// The VM's ToPropertyKey of the register `source`. A raise is stashed for the runner.
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        fn property_key(
            &mut self,
            stage: &mut Concrete<Arenas>,
            source: Register,
        ) -> Option<(u64, Self::Fact)> {
            let value = Value::from_bits(self.read(stage, source));
            let program = self.program;
            let key = self.vm().to_property_key(program, value);
            self.answer(key.map(Some))
        }
    };
}
pub(in crate::vm) use vm_frame_checks;
pub(in crate::vm) use vm_host_steps;

mod access_steps;
mod binding_steps;
mod getter_reads;
mod host_frame;
pub use host_frame::HostRegisters;
pub(super) use host_frame::*;

use super::*;
use crate::bytecode::{FieldLookup, Operand, Register, WideInstruction};
use crate::staged::{
    ArithFrame, Concrete, Constant, Edge, EnvironmentFrame, Frame, GatheredCall, GeneralBinary,
    GlobalFrame, GlobalName, KeyedStore, LocalStep, NamedStore, NoPlans, NumericFrame,
    OperandValues, Operation, PropertyFrame, Protocol, Step,
};

/// `result`'s value, or `None` with its error kept in `raised`: how a VM frame's row (`HostFrame`,
/// `InterpreterFrame`) answers a VM check that may raise, which the row's runner then throws.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

/// `result`'s value as a row's general answer: its bits with `fact`, or `None` with its error kept
/// in `raised`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn stash_value<F>(
    raised: &mut Option<JsError>,
    result: Result<Value, JsError>,
    fact: F,
) -> Option<(u64, F)> {
    stash_raise(raised, result).map(|value| (value.to_bits(), fact))
}

/// `result`'s truth as a row's general answer: the boolean's bits with `fact`, or `None` with its
/// error kept in `raised`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn stash_truth<F>(
    raised: &mut Option<JsError>,
    result: Result<bool, JsError>,
    fact: F,
) -> Option<(u64, F)> {
    stash_raise(raised, result).map(|holds| (Value::boolean(holds).to_bits(), fact))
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
    /// The value of a call-out's operand `operand` read by `owner`: a register of the owner, a program constant,
    /// or the field or local the owner's frame names (`resolve_operand`).
    pub(super) fn call_out_operand(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        operand: Operand,
    ) -> Result<Value, JsError> {
        match operand.decode() {
            Some(crate::bytecode::OperandRef::Register(register)) => {
                Ok(self.owner_register(owner, register))
            }
            Some(crate::bytecode::OperandRef::Constant(index)) => Ok(self
                .active_constant(usize::from(index))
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
            crate::staged::NumericUpdate::Step { decrement } => {
                self.inc_dec_value(p, value, decrement)
            }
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

    /// The VM's binary operator `binary` of its operands read by `owner` (`NumericFrame::general_binary`).
    pub(super) fn general_binary(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        binary: GeneralBinary,
    ) -> Result<Value, JsError> {
        let [left, right] = self.binary_operands(p, owner, binary)?;
        self.binary(p, binary.operator, left, right)
    }

    /// The truth of the VM's binary operator `binary` of its operands read by `owner`
    /// (`NumericFrame::general_decision`).
    pub(super) fn general_decision(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        binary: GeneralBinary,
    ) -> Result<bool, JsError> {
        let [left, right] = self.binary_operands(p, owner, binary)?;
        self.binary_truthy(p, binary.operator, left, right)
    }

    /// The values of a binary operator's operands read by `owner` (`call_out_operand`).
    fn binary_operands(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        GeneralBinary { left, right, .. }: GeneralBinary,
    ) -> Result<[Value; 2], JsError> {
        Ok([
            self.call_out_operand(p, owner, left)?,
            self.call_out_operand(p, owner, right)?,
        ])
    }

    /// An iteration or spread `step` of its operand values, or a receiver's constant fields
    /// test: the value it defines, if any (`AppendArray` defines none).
    pub fn protocol_step(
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
            Protocol::RestView { get, fixed, rest } => self
                .rest_view_step(p, site, (get, fixed, rest), array, source)
                .map(Some),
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn appends_in_room(&mut self, array: Value, value: Value, holes: usize) -> bool {
        holes == 0 && crate::staged::elements::concrete_append_in_room(&mut self.heap, array, value)
    }

    /// The owner a call-out of `operation` made by a lane's helper runs for: the running
    /// activation where the step reads its names or locals (`LocalStep::names_activation`), else
    /// the innermost frame.
    pub fn call_out_owner(&mut self, names_activation: bool) -> VarOwner {
        if names_activation {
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
            .unwrap_or_else(|| panic!("a value step decodes: {:?}", i.op()));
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
        self.host_row(p, site, row, &mut OwnerRegisters)
            .map(drop)
            .map_err(|raised| {
                raised.unwrap_or_else(|| panic!("a step left to the VM raised: {op:?}"))
            })
    }

    /// The call-out row `instruction` of `function`, whose next record is `resume`, made in place
    /// over `registers` (a runner's own register file): its destination written through them, and
    /// the edge a decision takes. An error the VM raised is returned.
    pub fn call_out_row<R: HostRegisters>(
        &mut self,
        p: &ResidualProgram,
        (function, resume): (u32, usize),
        instruction: WideInstruction,
        mut registers: R,
    ) -> Result<Option<Edge>, JsError> {
        let row = Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::of(p))
            .expect("a call-out row decodes");
        let site = CallSite {
            owner: self.running_owner(),
            function,
            resume,
        };
        self.host_row(p, site, row, &mut registers)
            .map_err(|raised| raised.expect("a call-out row left to the VM raised"))
    }

    /// `row` on the host frame over `registers`: the edge it took, if any, or what the VM raised
    /// (`None` where the row left with nothing raised). The registers are behind `dyn`, so the staged step has one
    /// host-frame instantiation, compiled here: a call-out is a slow path, and a copy of the whole step per runner's
    /// register file (the lane runner's in the engine) doubled the engine crate's code and its build's memory.
    fn host_row(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        row: Operation<u64, ()>,
        registers: &mut dyn HostRegisters,
    ) -> Result<Option<Edge>, Option<JsError>> {
        let mut stage = self.heap_reads().reading_stage();
        let mut frame = HostFrame {
            vm: self,
            program: p,
            site,
            registers,
            raised: None,
        };
        match crate::staged::step(&mut stage, &mut frame, row) {
            Step::Value(_) => Ok(None),
            Step::Control(HostControl::Edge(edge)) => Ok(Some(edge)),
            Step::Control(HostControl::Suspend(_)) => unreachable!("a host row does not suspend"),
            Step::Unresolved => Err(frame.raised),
        }
    }
}
