//! The interpreter frame's host steps (`HostStepFrame`): the steps a row leaves to the host, made by the VM
//! at the frame's site.

use super::*;
use crate::staged::Arenas;
use crate::vm::call_out::vm_host_steps;

impl InterpreterFrame<'_> {
    /// The site the frame's steps are made at: its own, since its registers belong to its VM frame and name no other owner.
    fn step_site(&self, _names_activation: bool) -> CallSite {
        self.site
    }
}

impl crate::staged::HostStepFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    /// A name's read, `typeof` and write at the frame's site; a script-top-level lexical binding is left to
    /// the VM's own call path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn global_name(
        &mut self,
        stage: &mut Concrete<Arenas>,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(u64, InterpreterFact)> {
        if let GlobalName::LexicalLoad { .. } | GlobalName::LexicalStore { .. } = name {
            return None;
        }
        let value = source.map(|register| Value::from_bits(self.read(stage, register)));
        let (program, site) = (self.program, self.site);
        let value = self.vm().global_name_step(program, site, name, value);
        self.answer(value)
    }

    /// The VM's read of a call's name at the frame's site: the callee and its `this`.
    fn name_call(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        atom: Atom,
        site: u16,
    ) -> Option<[(u64, InterpreterFact); 2]> {
        let (program, call_site) = (self.program, self.site);
        let read = self.vm().name_call_step(program, call_site, (atom, site));
        crate::vm::call_out::stash_raise(&mut self.raised, read).map(|(callee, this)| {
            [
                (callee.to_bits(), InterpreterFact::Value),
                (this.to_bits(), InterpreterFact::Value),
            ]
        })
    }

    /// The async iterator and template object steps the frame answers at its site (`protocol_row`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, InterpreterFact)> {
        self.protocol_row(stage, step, operands)
    }
    vm_host_steps!();
}
