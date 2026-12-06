//! The host frame of staged rows: the VM answers a row's call-out in place, with no suspension.

use super::*;

/// The interpreter's frame for staged rows: the running frame's live registers, and the VM that
/// answers a row's call-out in place. Its suspension hooks are `suspension`'s.
pub(in crate::vm) struct HostFrame<'a> {
    pub(in crate::vm) vm: &'a mut Vm,
    pub(in crate::vm) program: &'a ResidualProgram,
    pub(in crate::vm) site: CallSite,
    /// What the VM raised, for the step's caller to throw.
    pub(in crate::vm) raised: Option<JsError>,
}

/// Where a row on the interpreter's frame sends control: an edge, or a suspension of the running
/// activation (`Vm::staged_suspend`).
pub(in crate::vm) enum HostControl {
    Edge(Edge),
    Suspend(crate::staged::Suspending<u64>),
}

impl Frame<Concrete> for HostFrame<'_> {
    type Fact = ();
    type Control = HostControl;

    fn fact(&self, _register: Register) {}

    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.vm.owner_register(self.site.owner, register).to_bits()
    }

    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, _fact: ()) {
        self.vm
            .set_owner_register(self.site.owner, register, Value::from_bits(value));
    }

    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }

    /// The running activation's `this`, where bound; an unbound `this` (a TDZ read) raises, which the
    /// row's caller throws.
    fn this_value(&mut self, _stage: &mut Concrete) -> Option<(u64, ())> {
        let this = self
            .vm
            .owner_this(self.program, self.site.owner)
            .expect("a this read names its frame");
        stash_raise(&mut self.raised, this).map(|this| (this.to_bits(), ()))
    }

    fn callee_value(&mut self, _stage: &mut Concrete) -> Option<(u64, ())> {
        Some((
            self.vm
                .owner_callee(self.site.owner)
                .expect("a callee read names its frame")
                .to_bits(),
            (),
        ))
    }

    fn define_this(&mut self, stage: &mut Concrete, destination: Register, this: u64) {
        self.write(stage, destination, this, ());
    }

    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }

    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        None
    }

    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> HostControl {
        HostControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    fn jump(&mut self, _stage: &mut Concrete) -> HostControl {
        HostControl::Edge(Edge::Target)
    }

    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }

    /// `RequireIteratorResult`'s object test: the VM's own check, which raises the iterator-result TypeError.
    fn object_like(&mut self, _stage: &mut Concrete, word: u64) -> Option<()> {
        let result = self
            .vm
            .require_iterator_result(self.program, Value::from_bits(word));
        stash_raise(&mut self.raised, result)
    }

    /// `RequireObjectCoercible`'s miss: the VM's own check, which raises for a `null` or `undefined` word.
    fn object_coercion_failed(&mut self, _stage: &mut Concrete, word: u64) {
        let result = self
            .vm
            .require_object_coercible(self.program, Value::from_bits(word));
        stash_raise(&mut self.raised, result);
    }

    /// `SetFunctionName` of `function` to the program atom `name` at cache `site`: the VM's naming.
    fn set_function_name(
        &mut self,
        _stage: &mut Concrete,
        function: u64,
        name: u32,
        site: u16,
    ) -> Option<()> {
        let result =
            self.vm
                .set_function_name(self.program, Value::from_bits(function), (name, site));
        stash_raise(&mut self.raised, result)
    }

    fn vm_step(
        &mut self,
        _stage: &mut Concrete,
        operation: CallOut,
        _result: Option<Register>,
    ) -> Option<(u64, ())> {
        let (vm, owner) = (&*self.vm, self.site.owner);
        let operands = operation
            .operands()
            .read(&self.program.method_arguments, |operand| {
                match operand.register_index() {
                    Some(register) => vm.owner_register(owner, register),
                    None => vm
                        .active_constant(usize::from(operand.payload()))
                        .expect("a call-out's constant is in its program"),
                }
            });
        match self
            .vm
            .call_out(self.program, self.site, operation, operands)
        {
            Ok(value) => Some((value.map_or(0, Value::to_bits), ())),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }
}

impl GlobalFrame<Concrete> for HostFrame<'_> {}

impl EnvironmentFrame<Concrete> for HostFrame<'_> {}

impl PropertyFrame<Concrete> for HostFrame<'_> {
    type Plans = NoPlans;

    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl crate::staged::ElementFrame<Concrete> for HostFrame<'_> {}

impl NumericFrame<Concrete> for HostFrame<'_> {
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        unreachable!("a call-out row has no numeric operand")
    }

    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        unreachable!("a call-out row has no numeric operand")
    }

    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    /// The host's registers hold tagged words, so an int32 a row computes is written as its
    /// tagged int (`IntCaseIndex`'s slot, which the branch table after it reads as an int).
    fn int_result(&mut self, _stage: &mut Concrete, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}
