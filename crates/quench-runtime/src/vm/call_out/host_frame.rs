//! The host frame of staged rows: the VM answers a row's call-out in place, with no suspension.

use crate::staged::Arenas;
use super::*;
use crate::staged::{Arenas, Slots, Sloppy, Strict, Strictness};

/// Where a host frame's row reads and writes its registers and call-out operands: the site owner's
/// (`OwnerRegisters`, a VM frame or window), or a register file its runner keeps, such as a lane
/// run's, which guest code the VM runs may move (each access re-reads it).
pub trait HostRegisters {
    fn read(&mut self, vm: &mut Vm, owner: VarOwner, register: Register) -> Value;
    fn write(&mut self, vm: &mut Vm, owner: VarOwner, register: Register, value: Value);
    /// A call-out operand: a register, a program constant, or a local the runner resolves.
    fn operand(&mut self, vm: &mut Vm, owner: VarOwner, operand: Operand) -> Value;
    /// The owner the VM makes a step for, which names the running activation where `names_activation`: the
    /// site's, unless the runner's registers belong to no VM frame (a lane run's activations), whose call-outs name the VM's (`Vm::call_out_owner`).
    fn call_owner(&mut self, _vm: &mut Vm, owner: VarOwner, _names_activation: bool) -> VarOwner {
        owner
    }
}

/// A register file behind a reference, as the host frame takes it (`Vm::host_row`).
impl<T: HostRegisters + ?Sized> HostRegisters for &mut T {
    fn read(&mut self, vm: &mut Vm, owner: VarOwner, register: Register) -> Value {
        (**self).read(vm, owner, register)
    }

    fn write(&mut self, vm: &mut Vm, owner: VarOwner, register: Register, value: Value) {
        (**self).write(vm, owner, register, value);
    }

    fn operand(&mut self, vm: &mut Vm, owner: VarOwner, operand: Operand) -> Value {
        (**self).operand(vm, owner, operand)
    }

    fn call_owner(&mut self, vm: &mut Vm, owner: VarOwner, names_activation: bool) -> VarOwner {
        (**self).call_owner(vm, owner, names_activation)
    }
}

/// The registers of the site's owner, a VM frame or window, as the interpreter runs it.
pub(in crate::vm) struct OwnerRegisters;

impl HostRegisters for OwnerRegisters {
    fn read(&mut self, vm: &mut Vm, owner: VarOwner, register: Register) -> Value {
        vm.owner_register(owner, register)
    }

    fn write(&mut self, vm: &mut Vm, owner: VarOwner, register: Register, value: Value) {
        vm.set_owner_register(owner, register, value);
    }

    fn operand(&mut self, vm: &mut Vm, owner: VarOwner, operand: Operand) -> Value {
        match operand.register_index() {
            Some(register) => vm.owner_register(owner, register),
            None => vm
                .active_constant(usize::from(operand.payload()))
                .expect("a call-out's constant is in its program"),
        }
    }
}

/// The interpreter's frame for staged rows: the running frame's live registers, and the VM that
/// answers a row's call-out in place. Its suspension hooks are `suspension`'s.
pub(in crate::vm) struct HostFrame<'a, R: HostRegisters = OwnerRegisters> {
    pub(in crate::vm) vm: &'a mut Vm,
    pub(in crate::vm) program: &'a ResidualProgram,
    pub(in crate::vm) site: CallSite,
    pub(in crate::vm) registers: R,
    /// What the VM raised, for the step's caller to throw.
    pub(in crate::vm) raised: Option<JsError>,
}

/// Where a row on the interpreter's frame sends control: an edge, or a suspension of the running
/// activation (`Vm::staged_suspend`).
pub(in crate::vm) enum HostControl {
    Edge(Edge),
    Suspend(crate::staged::Suspending<u64>),
}

/// The host frame's registers are its owner's, read and written through the runner's `HostRegisters` with
/// the VM the frame holds; a host word is tagged, so a write's fact is `()`.
impl<R: HostRegisters> Slots for HostFrame<'_, R> {
    type Fact = ();

    fn load(&mut self, register: Register) -> Value {
        self.registers.read(self.vm, self.site.owner, register)
    }

    fn store(&mut self, register: Register, value: Value) {
        self.registers.write(self.vm, self.site.owner, register, value);
    }

    fn value_of(&self, _fact: (), word: u64) -> Value {
        Value::from_bits(word)
    }
}

impl<R: HostRegisters> Frame<Concrete<Arenas>> for HostFrame<'_, R> {
    type Fact = ();
    type Control = HostControl;

    fn fact(&self, _register: Register) {}

    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.registers
            .read(self.vm, self.site.owner, register)
            .to_bits()
    }

    fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, _fact: ()) {
        let value = Value::from_bits(value);
        self.registers
            .write(self.vm, self.site.owner, register, value);
    }

    fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        Value::DELETED.to_bits()
    }

    /// The running activation's `this`, where bound; an unbound `this` (a TDZ read) raises, which the
    /// row's caller throws.
    fn this_value(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, ())> {
        let this = self
            .vm
            .owner_this(self.program, self.site.owner)
            .expect("a this read names its frame");
        stash_raise(&mut self.raised, this).map(|this| (this.to_bits(), ()))
    }

    fn callee_value(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, ())> {
        Some((
            self.vm
                .owner_callee(self.site.owner)
                .expect("a callee read names its frame")
                .to_bits(),
            (),
        ))
    }

    fn define_this(&mut self, stage: &mut Concrete<Arenas>, destination: Register, this: u64) {
        self.write(stage, destination, this, ());
    }

    fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }

    fn truthiness(&mut self, _stage: &mut Concrete<Arenas>, _register: Register) -> Option<bool> {
        None
    }

    fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> HostControl {
        HostControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> HostControl {
        HostControl::Edge(Edge::Target)
    }

    fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }

    /// `RequireIteratorResult`'s object test: the VM's own check, which raises the iterator-result TypeError.
    fn object_like(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> Option<()> {
        let result = self
            .vm
            .require_iterator_result(self.program, Value::from_bits(word));
        stash_raise(&mut self.raised, result)
    }

    /// `RequireObjectCoercible`'s miss: the VM's own check, which raises for a `null` or `undefined` word.
    fn object_coercion_failed(&mut self, _stage: &mut Concrete<Arenas>, word: u64) {
        let result = self
            .vm
            .require_object_coercible(self.program, Value::from_bits(word));
        stash_raise(&mut self.raised, result);
    }

    /// `SetFunctionName` of `function` to the program atom `name` at cache `site`: the VM's naming.
    fn set_function_name(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        function: u64,
        name: u32,
        site: u16,
    ) -> Option<()> {
        let result =
            self.vm
                .set_function_name(
                    self.program,
                    Value::from_bits(function),
                    (Atom::from_raw(name), site),
                );
        stash_raise(&mut self.raised, result)
    }
}

impl<R: HostRegisters> crate::staged::HostStepFrame<Concrete<Arenas>> for HostFrame<'_, R> {
    /// The VM's protocol step `step` over its operand registers, made for the owner the step names. A raise
    /// is stashed for the runner.
    fn protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: Protocol,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(u64, ())> {
        let (first, second) = (
            self.operand_value(stage, first),
            self.operand_value(stage, second),
        );
        let site = self.step_site(step.names_activation());
        let value = self
            .vm
            .protocol_step(self.program, site, step, first, second);
        self.answer(value)
    }

    /// The VM's step over the running activation's locals, made for the owner the step names. A raise is
    /// stashed for the runner.
    fn local_step(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, ())> {
        let value = self.operand_value(stage, operand);
        let site = self.step_site(step.names_activation());
        let value = self.vm.local_step(self.program, site, step, value);
        self.answer(value)
    }

    /// The VM's call or construction whose arguments it gathers, of the operand values read from the
    /// frame's registers. A raise is stashed for the runner.
    fn gathered_call(&mut self, _stage: &mut Concrete<Arenas>, call: GatheredCall) -> Option<(u64, ())> {
        let (vm, registers, owner) = (&mut *self.vm, &mut self.registers, self.site.owner);
        let OperandValues {
            fixed: [callee, receiver],
            list,
        } = call
            .operands()
            .read(&self.program.method_arguments, |operand| {
                registers.operand(vm, owner, operand)
            });
        let site = self.step_site(false);
        let value = match call.receiver {
            Some(_) => {
                self.vm
                    .spread_call(self.program, site, call.passing, [callee, receiver], &list)
            }
            None => self
                .vm
                .super_call(self.program, call.passing, callee, &list),
        };
        self.answer(value.map(Some))
    }

    /// The VM's element read of a for-in's enumerated key. A raise is stashed for the runner.
    fn enumerated_get(
        &mut self,
        stage: &mut Concrete<Arenas>,
        base: Register,
        key: Register,
    ) -> Option<(u64, ())> {
        let (base, key) = (
            self.register_value(stage, base),
            self.register_value(stage, key),
        );
        let value = self.vm.get_index(self.program, base, key);
        self.answer(value.map(Some))
    }

    /// The VM's deletion of a reference, strict where the row or the running function is. A raise is
    /// stashed for the runner.
    fn delete_reference<T: Strictness>(
        &mut self,
        stage: &mut Concrete<Arenas>,
        base: Register,
        key: Register,
    ) -> Option<(u64, ())> {
        let (base, key) = (
            self.register_value(stage, base),
            self.register_value(stage, key),
        );
        let strict = T::STRICT || self.program.function(self.site.function as usize).strict;
        let value = match strict {
            true => self.vm.delete_reference_property_mode::<Strict>(self.program, base, key),
            false => self.vm.delete_reference_property_mode::<Sloppy>(self.program, base, key),
        };
        self.answer(value.map(Some))
    }

    /// The VM's global-name step `name`, made for the running activation. A raise is stashed for the runner.
    fn global_name(
        &mut self,
        stage: &mut Concrete<Arenas>,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(u64, ())> {
        let value = self.operand_value(stage, source);
        let site = self.step_site(true);
        let value = self.vm.global_name_step(self.program, site, name, value);
        self.answer(value)
    }
    /// The VM's next for-in key of the state in register `state`. A raise is stashed for the runner.
    fn for_in_next(&mut self, stage: &mut Concrete<Arenas>, state: Register) -> Option<(u64, ())> {
        let state = Value::from_bits(self.read(stage, state));
        let key = self.vm.for_in_next(self.program, state);
        stash_raise(&mut self.raised, key).map(|key| (key.unwrap_or(Value::DELETED).to_bits(), ()))
    }
    /// The VM's ToPropertyKey of the register `source`. A raise is stashed for the runner.
    fn property_key(&mut self, stage: &mut Concrete<Arenas>, source: Register) -> Option<(u64, ())> {
        let value = Value::from_bits(self.read(stage, source));
        let key = self.vm.to_property_key(self.program, value);
        stash_raise(&mut self.raised, key).map(|key| (key.to_bits(), ()))
    }
}

impl<R: HostRegisters> HostFrame<'_, R> {
    /// The value of a step's operand register, where the step names one.
    fn operand_value(&mut self, stage: &mut Concrete<Arenas>, register: Option<Register>) -> Option<Value> {
        Some(self.register_value(stage, register?))
    }

    /// The values of a binary operator's operands, each a register or a constant the owner reads.
    fn binary_operands(&mut self, GeneralBinary { left, right, .. }: GeneralBinary) -> [Value; 2] {
        let (vm, owner) = (&mut *self.vm, self.site.owner);
        [left, right].map(|operand| self.registers.operand(vm, owner, operand))
    }

    /// The value in `register`.
    fn register_value(&mut self, stage: &mut Concrete<Arenas>, register: Register) -> Value {
        Value::from_bits(self.read(stage, register))
    }

    /// The site a step is made at: the owner it names (`HostRegisters::call_owner`).
    fn step_site(&mut self, names_activation: bool) -> CallSite {
        let owner = self
            .registers
            .call_owner(self.vm, self.site.owner, names_activation);
        CallSite { owner, ..self.site }
    }

    /// The answer of a VM step: the word it defines, a placeholder where it defines none. A raise is
    /// stashed for the runner.
    fn answer(&mut self, value: Result<Option<Value>, JsError>) -> Option<(u64, ())> {
        stash_raise(&mut self.raised, value).map(|value| (value.map_or(0, Value::to_bits), ()))
    }
}

impl<R: HostRegisters> GlobalFrame<Concrete<Arenas>> for HostFrame<'_, R> {}

impl<R: HostRegisters> EnvironmentFrame<Concrete<Arenas>> for HostFrame<'_, R> {}

impl<R: HostRegisters> PropertyFrame<Concrete<Arenas>> for HostFrame<'_, R> {
    type Plans = NoPlans;

    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl<R: HostRegisters> crate::staged::ElementFrame<Concrete<Arenas>> for HostFrame<'_, R> {}

/// The host frame proves no Number: its registers hold tagged words it does not decode, so a Number
/// row takes the VM's general operator in place, whose result is a tagged value (`Fact` is `()`).
impl<R: HostRegisters> crate::staged::AllocationFrame<Concrete<Arenas>> for HostFrame<'_, R> {}

impl<R: HostRegisters> ArithFrame<Concrete<Arenas>> for HostFrame<'_, R> {
    type Number = quench_edge::Value<quench_edge::Number>;

    fn int_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        None
    }

    fn number_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        None
    }

    fn prove_number(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _register: Register,
        _miss: (),
    ) -> Option<quench_edge::Value<quench_edge::Number>> {
        None
    }

    fn general_operators(&self) -> bool {
        true
    }

    /// The VM's unary operator of the register `source`. A raise is stashed for the runner.
    fn general_unary(
        &mut self,
        stage: &mut Concrete<Arenas>,
        operator: u32,
        source: Register,
    ) -> Option<(u64, ())> {
        let operand = Value::from_bits(self.read(stage, source));
        let result = self.vm.unary(self.program, operator, operand);
        stash_raise(&mut self.raised, result).map(|value| (value.to_bits(), ()))
    }

    /// The VM's binary operator of its operands. A raise is stashed for the runner.
    fn general_binary(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binary: GeneralBinary,
    ) -> Option<(u64, ())> {
        let [left, right] = self.binary_operands(binary);
        let result = self.vm.binary(self.program, binary.operator, left, right);
        stash_raise(&mut self.raised, result).map(|value| (value.to_bits(), ()))
    }

    /// The truth of the VM's binary operator of its operands. A raise is stashed for the runner.
    fn general_decision(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binary: GeneralBinary,
    ) -> Option<(u64, ())> {
        let [left, right] = self.binary_operands(binary);
        let result = self
            .vm
            .binary_truthy(self.program, binary.operator, left, right);
        stash_raise(&mut self.raised, result).map(|holds| (Value::boolean(holds).to_bits(), ()))
    }

    /// The VM's numeric update of the register `source`. A raise is stashed for the runner.
    fn general_update(
        &mut self,
        stage: &mut Concrete<Arenas>,
        update: crate::staged::NumericUpdate,
        source: Register,
    ) -> Option<(u64, ())> {
        let operand = Value::from_bits(self.read(stage, source));
        let result = self.vm.numeric_update_of(self.program, update, operand);
        stash_raise(&mut self.raised, result).map(|value| (value.to_bits(), ()))
    }

    /// The host's registers hold tagged words, so an int32 a row computes is written as its
    /// tagged int (`IntCaseIndex`'s slot, which the branch table after it reads as an int).
    fn int_result(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl<R: HostRegisters> NumericFrame<Concrete<Arenas>> for HostFrame<'_, R> {}
