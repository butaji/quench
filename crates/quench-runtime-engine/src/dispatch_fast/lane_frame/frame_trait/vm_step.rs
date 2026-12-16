//! The host routes of the lane frame: operators, decisions, constant fields, protocol steps and environment
//! slots, each answered by the step that owns it.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8> LaneFrame<ACC> {
    /// `frame_protocol` out of line (`Frame::out_of_line`).
    #[inline(never)]
    pub(super) fn out_of_line_protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, Boxing)> {
        self.frame_protocol(stage, step, operands)
    }

    /// Whether a receiver holds the constant fields its site caches, read in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frame_constant_field_held(
        &mut self,
        receiver: Register,
        site: u16,
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        let receiver = self.read_value(receiver);
        // SAFETY: the host's context is the running lane's.
        let held = unsafe { constant_fields_value(host.cx, receiver, site) };
        Some((Value::boolean(held).to_bits(), Boxing::Value))
    }

    /// A protocol step: a receiver's constant fields test, which reads one cache entry and the receiver's
    /// shape in place; a Wasm GC value step; else the lane's fast arm (`fast_protocol_step`), its operands
    /// read element by element.
    #[inline]
    fn frame_protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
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
        if let Some((cx, next, gc_step)) = self.gc_values
            && let Some(instruction) = protocol.wasm_instruction()
        {
            // SAFETY: the running lane's context and register file, live for the row's step.
            return unsafe { gc_step(cx, self.registers, instruction, next) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        let cx = self.names?;
        // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
        // frame's address and keeps every field of the frame in memory on each row entry.
        let operands = [
            self.step_operand(stage, first),
            self.step_operand(stage, second),
        ];
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { fast_protocol_step(cx, protocol, operands) }
            .map(|value| (value.to_bits(), Boxing::Value))
    }

    /// The value of a protocol step's operand register, where the step names one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn step_operand(&mut self, stage: &mut Concrete<Arenas>, register: Option<Register>) -> Option<Value> {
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
                let EnvironmentReads { context, .. } = self.environment?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { environment_slot_read(context, slot) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            LocalStep::Store {
                slot,
                initialize: false,
            } if self.scope.is_none() => {
                let EnvironmentReads { context, .. } = self.environment?;
                let value = self.registers.get(operand?);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { environment_slot_write(context, slot, value, false) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            LocalStep::Clone { plan } => self.frame_environment_clone(plan),
            _ => None,
        }
    }

    /// The clone of the environment the row's plan names. It defines no register; its word is a
    /// placeholder the row does not write.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn frame_environment_clone(&mut self, plan: u32) -> Option<(u64, Boxing)> {
        let EnvironmentClones { context, window } = self.clones?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe { super::super::clone_environment_of(context, self.registers, window, plan) }
            .then_some((Value::UNDEFINED.to_bits(), Boxing::Value))
    }
}
