//! The host routes of the lane frame: operators, decisions, constant fields, protocol steps and environment
//! slots, each answered by the step that owns it.

use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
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

    /// The lane's binary operator of its operands, by the running lane's pure operator (`NumericFrame::general_binary`):
    /// the row reads the operands and calls the operator out of line with their values, so no call takes the frame.
    #[inline(always)]
    pub(crate) fn frame_general_binary(
        &mut self,
        stage: &mut Concrete,
        binary: GeneralBinary,
    ) -> Option<(u64, Boxing)> {
        let (context, operate) = self.binary?;
        let [left, right] = self.binary_operands(stage, binary)?;
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { operate(context, binary.operator, left, right) }.map(|value| (value.to_bits(), Boxing::Value))
    }

    /// The truth of the lane's binary operator of its operands (`NumericFrame::general_decision`): the lane's steady
    /// decision where the row carries it, else the pure operator's boolean (a relation's, an equality's). A value
    /// that is no boolean leaves the row, whose ToBoolean is the interpreter's. Out of line (`Frame::out_of_line`).
    #[inline(never)]
    pub(crate) fn frame_general_decision(
        &mut self,
        stage: &mut Concrete,
        binary: GeneralBinary,
    ) -> Option<(u64, Boxing)> {
        let Some(Decisions { context, decide, .. }) = self.decisions else {
            return self
                .frame_general_binary(stage, binary)
                .filter(|&(word, _)| Value::from_bits(word).as_bool().is_some());
        };
        let [left, right] = self.binary_operands(stage, binary)?;
        decide(context, binary.operator, left, right).map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
    }

    /// The values of a binary operator's operands, each a register or a constant the frame reads.
    #[inline(always)]
    fn binary_operands(&mut self, stage: &mut Concrete, GeneralBinary { left, right, .. }: GeneralBinary) -> Option<[Value; 2]> {
        Some([
            Value::from_bits(self.operand_word(stage, left)?),
            Value::from_bits(self.operand_word(stage, right)?),
        ])
    }

    /// The lane's unary operator of the register `source`, by the running lane's operator (`Frame::general_unary`),
    /// called out of line with the operand's value.
    #[inline(always)]
    pub(crate) fn frame_general_unary(
        &mut self,
        operator: u32,
        source: Register,
    ) -> Option<(u64, Boxing)> {
        let ((context, _), unary) = (self.binary?, self.unary?);
        let operand = self.read_value(source);
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { unary(context, operator, operand) }.map(|value| (value.to_bits(), Boxing::Value))
    }

    /// Whether a receiver holds the constant fields its site caches, read in place.
    #[inline]
    fn frame_constant_field_held(
        &mut self,
        receiver: Register,
        site: u16,
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        let receiver = self.read_value(receiver);
        // SAFETY: the host's context is the running lane's.
        let held = unsafe { (host.constant_fields)(host.cx, receiver, site) };
        Some((Value::boolean(held).to_bits(), Boxing::Value))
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
            return self.frame_constant_field_held(receiver, site);
        }
        // A Wasm GC value step: the interpreter's own (`Vm::wasm_gc_value_step`) over the running frame's
        // registers, inlined, so a row of one opcode keeps only that opcode's arm. A trap or miss, which
        // writes nothing, is the row's miss: the general step raises it. The frame carries `gc_values` only
        // for a GC value row (`row_frame_of`), whose opcode the step is instantiated for, so the test folds.
        if let Some((context, next, gc_step)) = self.gc_values
            && let Some(instruction) = protocol.wasm_instruction()
        {
            // SAFETY: the running lane's context and register file, live for the row's step.
            return unsafe { gc_step(context.cast(), self.registers, instruction, next) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        let (context, step) = self.names?;
        // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
        // frame's address and keeps every field of the frame in memory on each row entry.
        let operands = [
            self.step_operand(stage, first),
            self.step_operand(stage, second),
        ];
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { step(context, protocol, operands) }.map(|value| (value.to_bits(), Boxing::Value))
    }

    /// The value of a protocol step's operand register, where the step names one.
    #[inline(always)]
    fn step_operand(&mut self, stage: &mut Concrete, register: Option<Register>) -> Option<Value> {
        self.operand_word(stage, Operand::register(register?))
            .map(Value::from_bits)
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

    /// A slot of a selectively captured environment (`environment_slot_read`), or a non-initializing
    /// store to a slot the frame's whole-storage write declines (`environment_slot_write`), or a clone.
    #[inline]
    fn frame_local_step(
        &mut self,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        match step {
            LocalStep::Load { slot } => {
                let EnvironmentReads {
                    context, slot_read, ..
                } = self.environment?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_read(context, slot) }.map(|value| (value.to_bits(), Boxing::Value))
            }
            LocalStep::Store {
                slot,
                initialize: false,
            } if self.scope.is_none() => {
                let EnvironmentReads {
                    context,
                    slot_write,
                    ..
                } = self.environment?;
                let value = self.registers.get(operand?);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_write(context, slot, value, false) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            LocalStep::Clone { plan } => self.frame_environment_clone(plan),
            _ => None,
        }
    }

    /// The clone of the environment the row's plan names. It defines no register; its word is a
    /// placeholder the row does not write.
    #[inline]
    fn frame_environment_clone(&mut self, plan: u32) -> Option<(u64, Boxing)> {
        let EnvironmentClones {
            context,
            window,
            run,
        } = self.clones?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe { run(context, self.registers, window, plan) }
            .then_some((Value::UNDEFINED.to_bits(), Boxing::Value))
    }
}
