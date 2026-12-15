use super::*;

impl<'a> InterpreterFrame<'a> {
    /// A named read at the running frame: its getter may run in place, so the read is the VM's `load_field_step`.
    pub(super) fn load_field_row(
        &mut self,
        lookup: FieldLookup,
        result: Option<Register>,
    ) -> Option<(u64, InterpreterFact)> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        let (program, site, allow) = (self.program, self.site, self.allow_inline_calls);
        let loaded = self
            .vm()
            .load_field_step(program, frame, site.resume, lookup, result, allow);
        self.loaded(loaded)
    }

    /// An indexed read: the same, for a proved symbol key's getter.
    pub(super) fn load_element_row(
        &mut self,
        base: Operand,
        key: Operand,
        result: Option<Register>,
    ) -> Option<(u64, InterpreterFact)> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        let (program, site, allow) = (self.program, self.site, self.allow_inline_calls);
        let vm = self.vm();
        let value = |operand: Operand| match operand.register_index() {
            Some(register) => vm.owner_register(site.owner, register.raw()),
            None => vm
                .active_constant(usize::from(operand.payload()))
                .expect("a call-out's constant is in its program"),
        };
        let operands = (value(base), value(key));
        let loaded = vm.load_element_step(program, frame, site.resume, operands, result, allow);
        self.loaded(loaded)
    }

    /// The value of a read the VM made, or the activation its getter pushed, which the run stops on (`pushed`).
    pub(super) fn loaded(
        &mut self,
        loaded: Result<Loaded, JsError>,
    ) -> Option<(u64, InterpreterFact)> {
        match loaded {
            Ok(Loaded::Value(value)) => Some((value.to_bits(), InterpreterFact::Value)),
            Ok(Loaded::Pushed(step)) => {
                self.pushed = Some(step);
                None
            }
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }
}
