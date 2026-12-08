//! The call-out routes of the lane frame's `vm_step`: constant fields, operators, decisions, protocol steps
//! and environment slots, each answered by the step that owns it.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    /// The lane frame's answer to a call-out; `None` when no step of the frame answers it.
    #[inline]
    pub(super) fn frame_vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: CallOut,
        _result: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        let capabilities = self.capabilities();
        // A receiver's constant fields test reads one cache entry and the receiver's shape in place.
        if let CallOut::Protocol {
            step: quench_runtime::staged::Protocol::ConstantFieldsHeld { site },
            operands: [_, Some(receiver)],
        } = operation
        {
            return self.frame_constant_field_held(capabilities.host()?, receiver, site);
        }
        if let Some((context, binary)) = capabilities.binary()
            && let Some((left, right, operator)) = binary_call(operation)
        {
            let (left, right) = (
                self.operand_word(stage, left)?,
                self.operand_word(stage, right)?,
            );
            let (left, right) = (Value::from_bits(left), Value::from_bits(right));
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { binary(context, operator, left, right) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        if let (CallOut::Unary { operator, value }, Some((context, _)), Some(unary)) =
            (operation, capabilities.binary(), capabilities.unary())
        {
            let operand = self.read_value(value);
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { unary(context, operator, operand) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        self.frame_operation(stage, &capabilities, operation)
    }

    /// Whether a receiver holds the constant fields its site caches, read in place.
    #[inline]
    fn frame_constant_field_held(
        &mut self,
        host: LaneHost,
        receiver: Register,
        site: u16,
    ) -> Option<(u64, Boxing)> {
        let receiver = self.read_value(receiver);
        // SAFETY: the host's context is the running lane's.
        let held = unsafe { (host.constant_fields)(host.cx, receiver, site) };
        Some((Value::boolean(held).to_bits(), Boxing::Value))
    }

    /// The decision, Wasm GC and protocol call-outs, and the environment slots and clones the rest of
    /// the frame answers (`frame_environment_operation`).
    #[inline]
    fn frame_operation(
        &mut self,
        stage: &mut Concrete,
        capabilities: &Capabilities,
        operation: CallOut,
    ) -> Option<(u64, Boxing)> {
        match operation {
            CallOut::Decide {
                left,
                right,
                operator,
            } => self.frame_decision(capabilities.decisions()?, operator, left, right),
            // A Wasm GC value step: the interpreter's own (`Vm::wasm_gc_value_step`) over the running
            // frame's registers, inlined, so a row of one opcode keeps only that opcode's arm. A trap or
            // miss, which writes nothing, is the row's miss: the general step raises it.
            // The frame carries `gc_values` only for a GC value row (`row_frame_of`), whose opcode the
            // step is instantiated for, so the test folds.
            CallOut::Protocol { step, .. }
                if let Some((context, next, gc_step)) = capabilities.gc_values()
                    && let Some(instruction) = step.wasm_instruction() =>
            {
                // SAFETY: the running lane's context and register file, live for the row's step.
                unsafe { gc_step(context.cast(), self.registers, instruction, next) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            CallOut::Protocol { .. } | CallOut::ForInNext { .. } | CallOut::PropertyKey { .. } => {
                self.frame_named_step(stage, capabilities.names()?, operation)
            }
            _ => self.frame_environment_operation(capabilities, operation),
        }
    }

    /// The steady decision of a pair the row's words leave (`Decisions::decide`).
    #[inline]
    fn frame_decision(
        &self,
        Decisions {
            context, decide, ..
        }: Decisions,
        operator: u32,
        left: Register,
        right: Register,
    ) -> Option<(u64, Boxing)> {
        let (left, right) = (self.read_value(left), self.read_value(right));
        decide(context, operator, left, right)
            .map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
    }

    /// A protocol, for-in or property-key step: its operands are read element by element and handed to
    /// the step with the call-out.
    #[inline]
    fn frame_named_step(
        &mut self,
        stage: &mut Concrete,
        (context, step): (*mut (), NamesStep),
        operation: CallOut,
    ) -> Option<(u64, Boxing)> {
        let operands = operation.operands().fixed;
        // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
        // frame's address and keeps every field of the frame in memory on each row entry.
        let first = match operands[0] {
            Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
            None => None,
        };
        let second = match operands[1] {
            Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
            None => None,
        };
        let operands = [first, second];
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { step(context, operation, operands) }.map(|value| (value.to_bits(), Boxing::Value))
    }

    /// A slot of a selectively captured or not yet made environment (`environment_slot_read`), or a
    /// store to a slot the frame's whole-storage write declines (`environment_slot_write`), or a clone.
    #[inline]
    fn frame_environment_operation(
        &mut self,
        capabilities: &Capabilities,
        operation: CallOut,
    ) -> Option<(u64, Boxing)> {
        match operation {
            CallOut::LoadEnvLocal { slot } => {
                let EnvironmentReads {
                    context, slot_read, ..
                } = capabilities.environment()?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_read(context, slot) }.map(|value| (value.to_bits(), Boxing::Value))
            }
            CallOut::StoreEnvLocal {
                source,
                slot,
                initialize,
            } if capabilities.scope().is_none() => {
                let EnvironmentReads {
                    context,
                    slot_write,
                    ..
                } = capabilities.environment()?;
                let value = self.registers.get(source);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_write(context, slot, value, initialize) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            CallOut::CloneEnv { plan } => {
                self.frame_environment_clone(capabilities.clones()?, plan)
            }
            _ => None,
        }
    }

    /// The clone of the environment the row's plan names. It defines no register; its word is a
    /// placeholder the row does not write.
    #[inline]
    fn frame_environment_clone(
        &mut self,
        EnvironmentClones {
            context,
            window,
            run,
        }: EnvironmentClones,
        plan: u32,
    ) -> Option<(u64, Boxing)> {
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe { run(context, self.registers, window, plan) }
            .then_some((Value::UNDEFINED.to_bits(), Boxing::Value))
    }
}
