//! The call-out routes of the lane frame's `vm_step` and `protocol`: constant fields, operators, decisions,
//! protocol steps and environment slots, each answered by the step that owns it.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    /// `frame_vm_step` out of line, the one place a call-out leaves the row (`Frame::out_of_line`); not cold, as a
    /// string concatenation's row takes it on its own path.
    #[inline(never)]
    pub(super) fn out_of_line_vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: CallOut,
        result: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        self.frame_vm_step(stage, operation, result)
    }

    /// `frame_protocol` out of line (`Frame::out_of_line`).
    #[inline(never)]
    pub(super) fn out_of_line_protocol(
        &mut self,
        stage: &mut Concrete,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, Boxing)> {
        self.frame_protocol(stage, step, operands)
    }

    /// The lane frame's answer to a call-out; `None` when no step of the frame answers it.
    #[inline]
    pub(super) fn frame_vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: CallOut,
        _result: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        if let Some((context, binary)) = self.capabilities().binary()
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
        self.frame_operation(operation)
    }

    /// The lane's unary operator of the register `source`, by the running lane's operator (`Frame::general_unary`).
    #[inline]
    pub(crate) fn frame_general_unary(&mut self, operator: u32, source: Register) -> Option<(u64, Boxing)> {
        let capabilities = self.capabilities();
        let ((context, _), unary) = (capabilities.binary()?, capabilities.unary()?);
        let operand = self.read_value(source);
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { unary(context, operator, operand) }.map(|value| (value.to_bits(), Boxing::Value))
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

    /// The decision call-out.
    #[inline]
    pub(super) fn frame_operation(&mut self, operation: CallOut) -> Option<(u64, Boxing)> {
        match operation {
            CallOut::Decide {
                left,
                right,
                operator,
            } => {
                let Decisions {
                    context, decide, ..
                } = self.capabilities().decisions()?;
                let (left, right) = (self.read_value(left), self.read_value(right));
                decide(context, operator, left, right)
                    .map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
            }
            _ => None,
        }
    }

    /// A protocol step: a receiver's constant fields test, which reads one cache entry and the receiver's
    /// shape in place; a Wasm GC value step; else the lane's fast arm (`fast_protocol_step`), its operands
    /// read element by element.
    #[inline]
    fn frame_protocol(
        &mut self,
        stage: &mut Concrete,
        protocol: Protocol,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(u64, Boxing)> {
        if let (Protocol::ConstantFieldsHeld { site }, Some(receiver)) = (protocol, second) {
            return self.frame_constant_field_held(self.capabilities().host()?, receiver, site);
        }
        // A Wasm GC value step: the interpreter's own (`Vm::wasm_gc_value_step`) over the running frame's
        // registers, inlined, so a row of one opcode keeps only that opcode's arm. A trap or miss, which
        // writes nothing, is the row's miss: the general step raises it. The frame carries `gc_values` only
        // for a GC value row (`row_frame_of`), whose opcode the step is instantiated for, so the test folds.
        if let Some((context, next, gc_step)) = self.capabilities().gc_values()
            && let Some(instruction) = protocol.wasm_instruction()
        {
            // SAFETY: the running lane's context and register file, live for the row's step.
            return unsafe { gc_step(context.cast(), self.registers, instruction, next) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        let (context, step) = self.capabilities().names()?;
        // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
        // frame's address and keeps every field of the frame in memory on each row entry.
        let operands = [self.step_operand(stage, first), self.step_operand(stage, second)];
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { step(context, protocol, operands) }.map(|value| (value.to_bits(), Boxing::Value))
    }

    /// The value of a protocol step's operand register, where the step names one.
    #[inline(always)]
    fn step_operand(&mut self, stage: &mut Concrete, register: Option<Register>) -> Option<Value> {
        self.operand_word(stage, Operand::register(register?)).map(Value::from_bits)
    }

    /// `frame_local_step` out of line (`Frame::out_of_line`).
    #[inline(never)]
    pub(super) fn out_of_line_local_step(
        &mut self,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        self.frame_local_step(step, operand)
    }

    /// A slot of a selectively captured or not yet made environment (`environment_slot_read`), or a
    /// store to a slot the frame's whole-storage write declines (`environment_slot_write`), or a clone.
    #[inline]
    fn frame_local_step(&mut self, step: LocalStep, operand: Option<Register>) -> Option<(u64, Boxing)> {
        let capabilities = self.capabilities();
        match step {
            LocalStep::Load { slot } => {
                let EnvironmentReads {
                    context, slot_read, ..
                } = capabilities.environment()?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_read(context, slot) }.map(|value| (value.to_bits(), Boxing::Value))
            }
            LocalStep::Store {
                slot,
                initialize,
            } if capabilities.scope().is_none() => {
                let EnvironmentReads {
                    context,
                    slot_write,
                    ..
                } = capabilities.environment()?;
                let value = self.registers.get(operand?);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_write(context, slot, value, initialize) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            LocalStep::Clone { plan } => self.frame_environment_clone(capabilities.clones()?, plan),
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
