//! The interpreter's register frame for staged rows: the running frame's registers and local
//! slots, read and written in place, and the VM's own answers to the rows it leaves to the VM
//! (captures, name reads and writes, `typeof`, suspensions, completions). A row the frame does not
//! decide is `Step::Unresolved`, and the general path takes it under the VM's own rules.

use crate::bytecode::{FieldLookup, Operand, Register, ResidualProgram, WideInstruction};
use crate::staged::CallFrame as _;
use crate::staged::invoke::CallForm;
use crate::staged::protocol_literals::LiteralStep;
use crate::staged::value::TypeofKind;
use crate::staged::{Allocation, CallOut, Concrete, Constant, Edge, Operation, Step};
use crate::vm::call_out::{CallSite, Loaded};
use crate::vm::var_owner::VarOwner;
use crate::vm::{ProgramId, StepResult, Suspended, Vm};
use crate::{JsError, Value};

mod allocation;
mod call_frame;
mod call_out_row;
mod call_out_steps;
mod frame_types;
mod load_rows;
mod numeric_rows;
mod row_run;
mod setup;
use allocation::make_allocation;
pub(in crate::vm) use frame_types::{
    InterpreterControl, InterpreterFact, InterpreterFrame, RowRun,
};

/// Whether the general loop may run `operation` as its staged row before its arms
/// (`InterpreterFrame::step_row`): the register, local, constant, capture, Number, compare,
/// property, name, `typeof`, `void`, completion and suspension rows the frame may answer. A row it
/// leaves runs the arm the operation's opcode has.
#[inline(always)]
// HAND-WRITTEN [Operation CompareJump; Operation ElementRead; Operation ElementWrite; Operation GetField; Operation GlobalTypeof; Operation JumpIf; Operation LoadCapture; Operation LoadConst; Operation LoadLocalChecked; Operation LoadLocalPlain; Operation LoadName; Operation Move; Operation Number; Operation Return; Operation SetField; Operation StoreCapture; Operation StoreLocalChecked; Operation StoreLocalPlain; Operation Suspend; Operation Throw; Operation Void; dispatches per opcode or row]
// Why: lists the operations that run as rows by name, one arm per opcode.
// Delete by: a row-run query on the staged row (staged/meaning.rs) answers this, and the opcode list goes.
pub(in crate::vm) fn runs_row(operation: Operation<u64, ()>) -> bool {
    matches!(
        operation,
        Operation::Move { .. }  // AUDIT(TOD-2539 #71b) open work order (do it, then delete this comment; never delete it unfixed): Classify this arm by frame effect (what it does to the frame), not by grouping Move and LoadLocalPlain variant names.
            | Operation::LoadLocalPlain { .. }
            | Operation::StoreLocalPlain { .. }
            | Operation::JumpIf { .. }
            | Operation::LoadConst { .. }
            | Operation::LoadCapture { .. }
            | Operation::StoreCapture { .. }
            | Operation::Number(_)
            | Operation::CompareJump { .. }
            | Operation::ElementRead { .. }
            | Operation::ElementWrite { .. }
            | Operation::GetField { .. }
            | Operation::SetField { .. }
            | Operation::LoadLocalChecked { .. }
            | Operation::StoreLocalChecked { .. }
            | Operation::LoadName { .. }
            | Operation::GlobalTypeof { .. }
            | Operation::Void { .. }
            | Operation::Return { .. }
            | Operation::Throw { .. }
            | Operation::Suspend {
                kind: crate::staged::Suspension::Await | crate::staged::Suspension::Yield { .. },
                ..
            }
    )
}

impl<'a> InterpreterFrame<'a> {
    /// The general call `form` of the call-family record `instruction` at resume PC `pc` on frame `frame`, run
    /// after the record's staged row declined (`CallFrame::call_general`). Its completion is `Done` where the
    /// call completed its result, else the step the VM's call ends in (`Stop`).
    #[inline(always)]
    pub(in crate::vm) fn call_row(
        vm: *mut Vm,
        program: &'a ResidualProgram,
        frame: usize,
        pc: usize,
        allow_inline_calls: bool,
        instruction: WideInstruction,
        form: CallForm,
    ) -> RowRun {
        let mut interpreted = Self::over(vm, program, frame, pc, allow_inline_calls);
        let step = interpreted.call_general(form, instruction, pc);
        if let Some(error) = interpreted.raised.take() {
            return RowRun::Stop(Err(error));
        }
        if let Some(pushed) = interpreted.pushed.take() {
            return RowRun::Stop(Ok(pushed));
        }
        match step {
            Some(_) => RowRun::Done(Edge::Following),
            None => RowRun::Declined,
        }
    }

    /// `operation` run on frame `frame`'s registers and locals and the VM's own answers, where it
    /// decides it (`RowRun::Declined` where it does not). `pc` is the resume PC of `instruction`,
    /// which a `Yield` takes its destination from.
    #[inline(always)]
    pub(in crate::vm) fn step_row(
        vm: *mut Vm,
        program: &'a ResidualProgram,
        frame: usize,
        pc: usize,
        allow_inline_calls: bool,
        instruction: WideInstruction,
        operation: Operation<u64, ()>,
    ) -> RowRun {
        let mut interpreted = Self::over(vm, program, frame, pc, allow_inline_calls);
        let step = crate::staged::step(
            &mut Concrete::new(std::ptr::null()),
            &mut interpreted,
            operation,
        );
        if let Some(error) = interpreted.raised.take() {
            return RowRun::Stop(Err(error));
        }
        if let Some(pushed) = interpreted.pushed.take() {
            return RowRun::Stop(Ok(pushed));
        }
        interpreted.run_of(vm, instruction, step)
    }
}

impl crate::staged::Frame<Concrete> for InterpreterFrame<'_> {
    type Fact = InterpreterFact;
    type Control = InterpreterControl;

    #[inline(always)]
    fn fact(&self, _register: Register) -> InterpreterFact {
        InterpreterFact::Value
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        // SAFETY: as `slot`.
        unsafe { *self.slot(register) }.to_bits()
    }

    #[inline(always)]
    fn write(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        value: u64,
        fact: InterpreterFact,
    ) {
        let value = match fact {
            InterpreterFact::Value => Value::from_bits(value),
            InterpreterFact::Double => Value::number(f64::from_bits(value)),
        };
        // SAFETY: as `slot`.
        unsafe { *self.slot(register) = value };
    }

    /// The interpreter's `this` is the frame's own, which the rows this frame decides never read.
    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }

    /// The running activation's bound `this`; an unbound one raises, which the runner throws.
    #[inline(always)]
    fn this_value(&mut self, _stage: &mut Concrete) -> Option<(u64, InterpreterFact)> {
        let (program, site) = (self.program, self.site);
        let this = self.vm().owner_this(program, site.owner)?;
        super::super::call_out::stash_raise(&mut self.raised, this)
            .map(|this| (this.to_bits(), InterpreterFact::Value))
    }

    #[inline(always)]
    fn callee_value(&mut self, _stage: &mut Concrete) -> Option<(u64, InterpreterFact)> {
        let site = self.site;
        Some((
            self.vm().owner_callee(site.owner)?.to_bits(),
            InterpreterFact::Value,
        ))
    }

    #[inline(always)]
    fn define_this(&mut self, stage: &mut Concrete, destination: Register, this: u64) {
        self.write(stage, destination, this, InterpreterFact::Value);
    }

    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, InterpreterFact) {
        (constant.value.to_bits(), InterpreterFact::Value)
    }

    /// ToBoolean of the register's value: an immediate's by its tag, a heap value's by its cell (`Vm::truthy`,
    /// which runs no guest code).
    #[inline(always)]
    fn truthiness(&mut self, stage: &mut Concrete, register: Register) -> Option<bool> {
        let value = Value::from_bits(self.read(stage, register));
        Some(
            value
                .truthiness()
                .unwrap_or_else(|| self.vm().truthy(value)),
        )
    }

    /// The `typeof` kind of the heap value `word`, by its cell (`Vm::typeof_kind`).
    fn type_of(&mut self, _stage: &mut Concrete, word: u64) -> Option<TypeofKind> {
        let index =
            crate::vm::coercion::typeof_name_index(self.vm().typeof_kind(Value::from_bits(word)));
        Some(TypeofKind::of_index(index as u64))
    }

    /// The interned `typeof` result string of the name index `name` (`Vm::typeof_names`).
    fn typeof_string(
        &mut self,
        _stage: &mut Concrete,
        name: u64,
    ) -> Option<(u64, InterpreterFact)> {
        Some((
            self.vm().atom_state.typeof_names[name as usize].to_bits(),
            InterpreterFact::Value,
        ))
    }

    #[inline(always)]
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> InterpreterControl {
        InterpreterControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    #[inline(always)]
    fn jump(&mut self, _stage: &mut Concrete) -> InterpreterControl {
        InterpreterControl::Edge(Edge::Target)
    }

    /// The entry a branch table's selector picks, the last one past the cases (`branch_table_case`): `step_row`
    /// leaves the table at it as `Edge::Entry`, and `run_row` takes it.
    #[inline(always)]
    fn branch_table(
        &mut self,
        _stage: &mut Concrete,
        index: u64,
        entries: u32,
    ) -> Option<InterpreterControl> {
        Some(InterpreterControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, InterpreterFact) {
        (Value::boolean(condition).to_bits(), InterpreterFact::Value)
    }

    #[inline(always)]
    fn load_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, InterpreterFact)> {
        if usize::from(slot) >= self.locals_len {
            return None;
        }
        // SAFETY: `slot` is inside the frame's local slots.
        let value = unsafe { *self.locals.add(usize::from(slot)) };
        Some((value.to_bits(), InterpreterFact::Value))
    }

    #[inline(always)]
    fn store_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        if usize::from(slot) >= self.locals_len {
            return false;
        }
        // SAFETY: `slot` is inside the frame's local slots.
        unsafe { *self.locals.add(usize::from(slot)) = Value::from_bits(value) };
        true
    }

    /// The VM's operation for a name read, a global `typeof` or a store, a for-in step, an async
    /// iterator and a template object (`CallOut`), at the frame's site. A raise is stashed for the runner.
    #[inline(always)]
    fn vm_step(
        &mut self,
        _stage: &mut Concrete,
        operation: CallOut,
        result: Option<Register>,
    ) -> Option<(u64, InterpreterFact)> {
        match operation {
            CallOut::LoadField { lookup } => self.load_field_row(lookup, result),
            CallOut::LoadElement { base, key } => self.load_element_row(base, key, result),
            operation => self.call_out_row(operation),
        }
    }

    /// Read the capture `slot`, `depth` scopes out, by the VM's binding rules. A raise (a binding in
    /// its temporal dead zone) is stashed for the runner.
    #[inline(always)]
    fn capture_slot(
        &mut self,
        _stage: &mut Concrete,
        depth: u16,
        slot: u16,
        _root: bool,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        match self.vm().capture(program, owner, depth, slot) {
            Ok(value) => Some((value.to_bits(), InterpreterFact::Value)),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }

    /// Store `value` to the capture `slot`, `depth` scopes out, by the VM's binding rules.
    #[inline(always)]
    fn store_capture(
        &mut self,
        _stage: &mut Concrete,
        depth: u16,
        slot: u16,
        value: u64,
    ) -> Option<()> {
        let (program, owner) = (self.program, self.site.owner);
        match self
            .vm()
            .store_capture(program, owner, depth, slot, Value::from_bits(value))
        {
            Ok(()) => Some(()),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }

    /// The frame's return of the register `register`: the completion the general loop makes of a `Return`.
    #[inline(always)]
    fn ret(&mut self, stage: &mut Concrete, register: Register) -> Option<InterpreterControl> {
        Some(InterpreterControl::Return(Value::from_bits(
            self.read(stage, register),
        )))
    }

    /// `Throw` of the value in `source`: the frame's completion, which the runner raises.
    #[inline(always)]
    fn raise(&mut self, stage: &mut Concrete, source: Register) -> Option<InterpreterControl> {
        Some(InterpreterControl::Throw(Value::from_bits(
            self.read(stage, source),
        )))
    }

    /// `StringCaseIndex`: the case the VM's table selects for `source` among the `count` program
    /// constants from `start` (`Vm::string_case_index`). Constants outside the program raise.
    #[inline(always)]
    fn case_index(
        &mut self,
        stage: &mut Concrete,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, InterpreterFact)> {
        let value = Value::from_bits(self.read(stage, source));
        self.case_index_of(value, start, count)
    }

    /// `RequireIteratorResult`'s object test: the VM's own check, which raises the iterator-result TypeError.
    #[inline(always)]
    fn object_like(&mut self, _stage: &mut Concrete, word: u64) -> Option<()> {
        let program = self.program;
        let result = self
            .vm()
            .require_iterator_result(program, Value::from_bits(word));
        super::super::call_out::stash_raise(&mut self.raised, result)
    }

    /// `RequireObjectCoercible`'s miss: the VM's own check, which raises for a `null` or `undefined` word.
    #[inline(always)]
    fn object_coercion_failed(&mut self, _stage: &mut Concrete, word: u64) {
        let program = self.program;
        let result = self
            .vm()
            .require_object_coercible(program, Value::from_bits(word));
        super::super::call_out::stash_raise(&mut self.raised, result);
    }

    /// `SetFunctionName` of `function` to the program atom `name` at cache `site`: the VM's naming.
    #[inline(always)]
    fn set_function_name(
        &mut self,
        _stage: &mut Concrete,
        function: u64,
        name: u32,
        site: u16,
    ) -> Option<()> {
        let program = self.program;
        let result = self
            .vm()
            .set_function_name(program, Value::from_bits(function), (name, site));
        super::super::call_out::stash_raise(&mut self.raised, result)
    }

    /// An array literal's element definition: the VM's definition into the fresh hole (`define_array_literal_element`).
    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut Concrete,
        array: u64,
        index: u32,
        value: u64,
    ) -> Option<()> {
        let program = self.program;
        let vm = self.vm();
        match vm.define_array_literal_element(
            program,
            Value::from_bits(array),
            index as usize,
            Value::from_bits(value),
        ) {
            Ok(()) => Some(()),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }

    /// `IteratorCleanupPush`: the running frame's cleanup stack takes `iterator` with its `done` register.
    #[inline(always)]
    fn iterator_push(
        &mut self,
        _stage: &mut Concrete,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        self.vm().call_stack.frames[frame]
            .active_iterators
            .push(crate::vm::ActiveIterator { iterator, done });
        Some(())
    }

    /// `IteratorCleanupPop`: the running frame's innermost cleanup entry is removed. An empty stack is
    /// the interpreter's underflow error, which the runner throws.
    #[inline(always)]
    fn iterator_pop(&mut self, _stage: &mut Concrete) -> Option<()> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        if self.vm().call_stack.frames[frame]
            .active_iterators
            .pop()
            .is_some()
        {
            return Some(());
        }
        self.raised = Some(JsError("iterator cleanup stack underflow".into()));
        None
    }

    /// The heap value `allocation` makes, defined into `destination`: the VM's own allocation of each literal,
    // HAND-WRITTEN [Operation Allocate]
    // Why: builds the Allocate row's value itself and stashes a raise for the runner, with no edge proof.
    // Delete by: build the value from the decoded Allocate row through the staged step, and let an edge fact mint the proof.
    /// closure, regexp, template and concatenation (`Operation::Allocate`). A raise is stashed for the runner.
    #[inline(always)]
    fn allocate_value(
        &mut self,
        stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let (program, call_site) = (self.program, self.site);
        let VarOwner::Frame(frame) = call_site.owner else {
            return None;
        };
        let made = make_allocation(self.vm(), program, call_site, frame, allocation)?;
        match made {
            Ok(value) => {
                self.write(stage, destination, value.to_bits(), InterpreterFact::Value);
                Some(value.to_bits())
            }
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }
}
