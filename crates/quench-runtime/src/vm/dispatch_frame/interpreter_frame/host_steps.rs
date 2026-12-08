//! The interpreter frame's host steps (`HostStepFrame`): the steps a row leaves to the host, made by the VM
//! at the frame's site.

use super::*;

impl crate::staged::HostStepFrame<Concrete> for InterpreterFrame<'_> {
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
    /// A name's read, `typeof` and write at the frame's site; a script-top-level lexical binding is left to
    /// the VM's own call path.
    #[inline(always)]
    fn global_name(
        &mut self,
        stage: &mut Concrete,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(u64, InterpreterFact)> {
        if let GlobalName::LexicalLoad { .. } | GlobalName::LexicalStore { .. } = name {
            return None;
        }
        let value = source.map(|register| Value::from_bits(self.read(stage, register)));
        let (program, site) = (self.program, self.site);
        let value = self.vm().global_name_step(program, site, name, value);
        self.answered(value)
    }

    /// The async iterator and template object steps the frame answers at its site (`protocol_row`).
    #[inline(always)]
    fn protocol(
        &mut self,
        stage: &mut Concrete,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, InterpreterFact)> {
        self.protocol_row(stage, step, operands)
    }
    /// The VM's next for-in key of the state in register `state`. A raise is stashed for the runner.
    #[inline(always)]
    fn for_in_next(
        &mut self,
        stage: &mut Concrete,
        state: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let state = Value::from_bits(self.read(stage, state));
        let program = self.program;
        let key = self.vm().for_in_next(program, state);
        crate::vm::call_out::stash_raise(&mut self.raised, key).map(|key| {
            (
                key.unwrap_or(Value::DELETED).to_bits(),
                InterpreterFact::Value,
            )
        })
    }
    /// The VM's ToPropertyKey of the register `source` at the frame's site. A raise is stashed for the runner.
    #[inline(always)]
    fn property_key(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let value = Value::from_bits(self.read(stage, source));
        let program = self.program;
        let key = self.vm().to_property_key(program, value);
        crate::vm::call_out::stash_raise(&mut self.raised, key)
            .map(|key| (key.to_bits(), InterpreterFact::Value))
    }
}
