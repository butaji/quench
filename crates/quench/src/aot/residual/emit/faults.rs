//! Faults and handlers of one residual function: the handler a protected instruction goes to, the thrown and
//! faulting values it writes, and the throw edge.
use super::*;

impl Emitter<'_, '_> {
    /// The handler that protects the instruction at `pc`, if one does (`kinds::handler`).
    pub(in crate::aot::residual) fn handler(&self, pc: usize) -> Option<quench_runtime::bytecode::Handler> {
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        kinds::handler(function, pc).copied()
    }

    /// Goes to `handler` from the instruction at `pc`, which raised the error record `error`: the kinds before the
    /// instruction, the handler's slot holding the error.
    pub(in crate::aot::residual) fn catch(
        &mut self,
        pc: usize,
        handler: quench_runtime::bytecode::Handler,
        error: ir::Value,
    ) -> Result<(), String> {
        let mut caught = self.state(pc)?;
        let slot = match handler.slot {
            Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
                Some(usize::from(register))
            }
            Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
                Some(self.registers + usize::from(local))
            }
            None => None,
        };
        if let Some(slot) = slot {
            *caught
                .get_mut(slot)
                .ok_or("a thrown value past the frame")? = Val::Failure;
            self.write(slot, &Val::Failure, Held::Pointer(error));
        }
        // A function that shares its locals keeps them in its record, where its local rows read them (`slot_plan`).
        if let Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) = handler.slot {
            self.write_boxed_local(usize::from(local), error)?;
        }
        self.enter(&caught, Some(pc), handler.target as usize)
    }

    /// Writes the caught `error` into local `local`, where a function that shares its locals keeps it in its record as a
    /// kind that is not whole (`slot_plan`).
    fn write_boxed_local(&mut self, local: usize, error: ir::Value) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        if !facts.is_boxed(self.index) {
            return Ok(());
        }
        let kind = facts
            .env
            .get(self.index as usize)
            .and_then(|locals| locals.get(local))
            .cloned()
            .unwrap_or(Val::Unset);
        if kind.whole() {
            return Ok(());
        }
        let place = object_emit::place((1 + local) * heap::FIELD_BYTES, &kind)?;
        let record = self.record_of(self.index);
        closed::field_write(self.b, record, place, error);
        Ok(())
    }

    /// The null object a field read or write at `pc` faults on, where its own function catches: the unwinder passes
    /// this frame for a fault (`unwind::from_fault`), so the object is tested and a `null` or `undefined` one goes to
    /// `handler` with the TypeError the signal edge would throw (`unwind::NULL_READ`).
    pub(in crate::aot::residual) fn own_fault(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<(), String> {
        let (slot, kind) = match kinds::faulting_object(&self.context(), state, instruction) {
            None => return Ok(()),
            Some((Some(slot), kind)) => (slot, kind),
            Some((None, _)) => {
                return Err(
                    "a field of a `this` that may be null, where its function catches".into(),
                );
            }
        };
        let Held::Pointer(object) = self.read(slot, &kind) else {
            return Err(format!("a field of {kind:?} that holds no pointer"));
        };
        let (present, absent) = (self.b.create_block(), self.b.create_block());
        code::branch_on_nullish(self.b, object, present, absent);
        self.b.switch_to_block(absent);
        let (bytes, length) = self.nullish_access_message(object, instruction);
        let record = self.error_record(pc, host::unwind::TYPE_ERROR, bytes, length);
        self.catch(pc, handler, record)?;
        self.b.switch_to_block(present);
        Ok(())
    }

    /// The engine's message of a field access on the nullish `object` (`object_get::species_diagnostics`,
    /// `object_assignment`): `null` or `undefined` by the object's word, then the field's name; as its bytes and length.
    fn nullish_access_message(
        &mut self,
        object: ir::Value,
        instruction: WideInstruction,
    ) -> (ir::Value, ir::Value) {
        let (verb, gerund, atom) = match heap::field_lookup_if_role(instruction) {
            Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) => {
                ("read", "reading", atom)
            }
            _ => ("set", "setting", instruction.atom_index()),
        };
        let name = self
            .module
            .program
            .atoms
            .get(atom as usize)
            .unwrap_or_default();
        let [null, undefined] = ["null", "undefined"].map(|kind| {
            format!("Cannot {verb} properties of {kind} ({gerund} '{name}')").into_bytes()
        });
        let pointer = self.module.pointer;
        let lengths = [null.len(), undefined.len()]
            .map(|length| code::constant(self.b, pointer, length as i64));
        let messages = [null, undefined].map(|message| self.data.address(self.b, message, pointer));
        let bytes = code::chosen(self.b, object, &messages);
        let length = code::chosen(self.b, object, &lengths);
        (bytes, length)
    }

    /// Throws what `register` holds at `pc` (`throw`).
    pub(in crate::aot::residual) fn raise(&mut self, pc: usize, state: &[Val], register: u16) -> Result<(), String> {
        let kind = kinds::register(state, register)?;
        let Held::Pointer(error) = self.read(usize::from(register), &kind) else {
            return Err(format!("a throw of {kind:?}"));
        };
        self.throw(pc, error)
    }

    /// Throws the error record `error` at `pc`: to the handler that protects it in this function, else through the throw
    /// edge, which resumes at a caller's handler (`unwind::quench_throw`) and never returns here.
    pub(in crate::aot::residual) fn throw(&mut self, pc: usize, error: ir::Value) -> Result<(), String> {
        if let Some(handler) = self.handler(pc) {
            return self.catch(pc, handler, error);
        }
        self.edge_call(Edge::Throw, &[error]);
        code::unreachable(self.b);
        Ok(())
    }
}
