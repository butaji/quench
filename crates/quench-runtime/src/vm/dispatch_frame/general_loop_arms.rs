//! The general loop's instruction step: the arms that complete an instruction without
//! allocating, collecting or throwing, and the general step for every other instruction.

use super::*;
use crate::staged::frame_arm::FrameArm;

impl Vm {
    /// Steps the iteration's instruction, or completes the step a native body already made,
    /// and goes on with its result.
    #[inline]
    pub(super) fn execute_instruction(
        &mut self,
        s: &mut GeneralLoop<'_>,
        native_step: Option<crate::vm::engine_types::JsNativeStep>,
    ) -> Result<Flow, JsError> {
        let instruction_pc = native_step
            .as_ref()
            .map_or(s.pc, |step| step.instruction_pc);
        let ins = s.cursor.instruction(instruction_pc);
        let step = if let Some(step) = native_step {
            step.result
        } else if !self.may_run_in_lane(s.cursor.program, s.residual()) {
            // An execution-only build steps only a record a loaded AOT image's body left at
            // (`Vm::may_run_in_lane`); without such an image nothing may run the program.
            return Err(self.interpreter_unavailable());
        } else if let Some(step) = self.interpret_instruction(s, ins, instruction_pc) {
            step
        } else {
            return Ok(Flow::Next);
        };
        self.complete_step(s, ins, instruction_pc, step)
    }

    /// Interprets `ins`: `None` where one of its fast arms completed it, else its step result.
    #[inline]
    fn interpret_instruction(
        &mut self,
        s: &mut GeneralLoop<'_>,
        ins: WideInstruction,
        instruction_pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        #[cfg(feature = "profile-memory")]
        self.core.heap.set_memory_allocation_site(
            s.cursor.program.raw(),
            s.cursor.function,
            instruction_pc,
        );
        s.pc += 1;
        #[cfg(feature = "profile-aggregate")]
        self.core.profile.opcode(
            ins.op() as usize,
            s.frame,
            s.cursor.program.raw(),
            s.cursor.function,
            instruction_pc,
        );
        #[cfg(feature = "profile-aggregate")]
        self.core.profile.object_literal_instruction(
            s.cursor.program.raw(),
            s.cursor.function,
            instruction_pc,
            ins.op(),
        );
        #[cfg(not(feature = "profile-aggregate"))]
        self.core.profile.opcode(ins.op() as usize);
        let arm = crate::staged::frame_arm::arm(ins.op());
        if self.fast_arm(s, arm, ins, instruction_pc) {
            return None;
        }
        Some(self.general_step(s, arm, ins, instruction_pc))
    }

    /// The step of an instruction no fast arm completed. Returns and inline calls produce their
    /// step result here rather than through the general `step` dispatch.
    #[inline]
    fn general_step(
        &mut self,
        s: &mut GeneralLoop<'_>,
        arm: FrameArm,
        ins: WideInstruction,
        instruction_pc: usize,
    ) -> Result<StepResult, JsError> {
        // GC inside a getter or native operation needs this instruction's root map.
        // SAFETY: `frame` names the active activation, which stays on the frame stack
        // for every iteration that dispatches it.
        debug_assert!(std::ptr::eq(
            s.published_pc,
            &self.call_stack.frames[s.frame].pc
        ));
        unsafe { *s.published_pc = instruction_pc };
        self.call_stack.frames[s.frame].pc_is_resume = false;
        // A call the lane made returned its callee's completion from this frame.
        if let Some(value) = s.returned_in_lane.take() {
            return Ok(StepResult::Return(value));
        }
        let p = s.residual();
        match arm {
            FrameArm::Return => Ok(StepResult::Return(self.read(s.frame, ins.register_a()))),
            FrameArm::Call if s.allow_inline_calls => {
                match self.try_inline_reflect_apply(p, s.frame, ins, s.pc) {
                    Some(result) => result,
                    None => match self.try_inline_user_call(p, s.frame, ins, s.pc) {
                        Some(result) => result,
                        None => self.step(p, s.frame, ins, &mut s.pc, s.allow_inline_calls),
                    },
                }
            }
            _ => self.step(p, s.frame, ins, &mut s.pc, s.allow_inline_calls),
        }
    }

    /// Completes `ins` where its arm runs no guest code and neither allocates, collects nor
    /// throws, so it needs neither the published root-map PC nor the general step result;
    /// whether it did.
    #[inline]
    fn fast_arm(
        &mut self,
        s: &mut GeneralLoop<'_>,
        arm: FrameArm,
        ins: WideInstruction,
        instruction_pc: usize,
    ) -> bool {
        match arm {
            FrameArm::LoadLocalPlain
            | FrameArm::StoreLocalPlain
            | FrameArm::Move
            | FrameArm::ConstLoad
            | FrameArm::LoadCapture => self.fast_slot_move(s.frame, arm, ins),
            FrameArm::JumpIf | FrameArm::CompareJump | FrameArm::Jump => {
                self.fast_branch(s, arm, ins, instruction_pc)
            }
            FrameArm::FieldStore | FrameArm::GetField | FrameArm::GetIndex | FrameArm::SetIndex => {
                self.fast_property_access(s.residual(), s.frame, arm, ins)
            }
            FrameArm::Binary | FrameArm::NumericArith | FrameArm::IncDec | FrameArm::ToNumeric => {
                self.fast_number_op(s.frame, arm, ins)
            }
            FrameArm::Other | FrameArm::Return | FrameArm::Call => false,
        }
    }

    /// Register and local moves, constant loads and cached plain captures.
    #[inline]
    fn fast_slot_move(&mut self, frame: usize, arm: FrameArm, ins: WideInstruction) -> bool {
        match arm {
            FrameArm::LoadLocalPlain => {
                // SAFETY: validated bytecode bounds the slot by Function.locals.
                let value = unsafe { self.read_validated_local(frame, ins.local_slot()) };
                self.write(frame, ins.result_register(), value);
                true
            }
            FrameArm::StoreLocalPlain => {
                let value = self.read(frame, ins.register_a());
                // SAFETY: validated bytecode bounds the slot by Function.locals.
                unsafe { self.write_validated_local(frame, ins.local_slot(), value) };
                if let Some(register) = ins.optional_register_b() {
                    self.write(frame, register, value);
                }
                true
            }
            FrameArm::Move => {
                self.write(
                    frame,
                    ins.result_register(),
                    self.read(frame, ins.register_b()),
                );
                true
            }
            FrameArm::ConstLoad => {
                let value = self.active_constant(ins.constant_index());
                self.write_produced(frame, ins.result_register(), value)
            }
            FrameArm::LoadCapture => {
                let value =
                    self.cached_plain_capture(frame, ins.capture_depth(), ins.capture_slot());
                self.write_produced(frame, ins.result_register(), value)
            }
            _ => false,
        }
    }

    /// Conditional jumps on ToBoolean or an inert comparison, and back edges that need no
    /// collection.
    #[inline]
    fn fast_branch(
        &mut self,
        s: &mut GeneralLoop<'_>,
        arm: FrameArm,
        ins: WideInstruction,
        instruction_pc: usize,
    ) -> bool {
        match arm {
            FrameArm::JumpIf => {
                // ToBoolean runs no guest code.
                let value = self.read(s.frame, ins.register_a());
                let truthy = self.truthy(value);
                #[cfg(feature = "profile-aggregate")]
                self.core
                    .profile
                    .branch_value(value.profile_kind() as usize, truthy);
                if truthy == crate::staged::frame_arm::jump_taken(ins) {
                    self.take_jump(s, ins, instruction_pc);
                }
                true
            }
            FrameArm::CompareJump => self.fast_compare_jump(s, ins, instruction_pc),
            // A back edge collects only once the allocation threshold is reached.
            FrameArm::Jump if !self.core.heap.should_collect() => {
                self.take_jump(s, ins, instruction_pc);
                true
            }
            _ => false,
        }
    }

    /// A comparison jump decided without conversion: a Number comparison, an identity
    /// equality or an instanceof reduced to a prototype walk.
    #[inline]
    fn fast_compare_jump(
        &mut self,
        s: &mut GeneralLoop<'_>,
        ins: WideInstruction,
        instruction_pc: usize,
    ) -> bool {
        let operator = ins.binary_operator_field();
        let Some((left, right)) = self.inert_operands(s.frame, ins) else {
            return false;
        };
        let Some(truthy) = self
            .number_comparison_truthy(operator, left, right)
            .or_else(|| self.identity_equality(operator, left, right))
            .or_else(|| self.instanceof_truthy(operator, left, right))
        else {
            return false;
        };
        self.core
            .profile
            .binary(operator as usize, ins.operand_b().0, ins.operand_c().0);
        if !truthy {
            self.take_jump(s, ins, instruction_pc);
        }
        true
    }

    /// Jumps to `ins`'s target, noting a back edge.
    #[inline]
    fn take_jump(&self, s: &mut GeneralLoop<'_>, ins: WideInstruction, instruction_pc: usize) {
        s.pc = ins.jump_target() as usize;
        if s.pc <= instruction_pc {
            self.note_back_edge(&mut s.cursor, instruction_pc + 1 - s.pc);
        }
    }

    /// Cached field reads and writes and present dense array elements.
    #[inline]
    fn fast_property_access(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        arm: FrameArm,
        ins: WideInstruction,
    ) -> bool {
        match arm {
            FrameArm::FieldStore => self.fast_field_store(p, frame, ins),
            FrameArm::GetField => self.fast_get_field(p, frame, ins),
            // A present dense array element is a data property (accessor indices are
            // stored as holes): reading it, or replacing it in an array without indexed
            // descriptors or frozen state, runs no guest code and cannot throw.
            FrameArm::GetIndex => {
                let value = self
                    .inert_operands(frame, ins)
                    .and_then(|(base, key)| self.dense_array_element(base, key));
                self.write_produced(frame, ins.result_register(), value)
            }
            FrameArm::SetIndex => {
                let (object, key) = (
                    self.read(frame, ins.register_b()),
                    self.read(frame, ins.register_c()),
                );
                self.try_replace_dense_element(object, key, self.read(frame, ins.register_a()))
            }
            _ => false,
        }
    }

    /// A cached own-data store writes a slot in place: it neither allocates nor throws.
    /// `this.x = v` is the same cached write with an authoritative `this`.
    #[inline]
    fn fast_field_store(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        ins: WideInstruction,
    ) -> bool {
        let receiver = ins
            .field_store_register()
            .map(|register| self.read(frame, register))
            .or_else(|| self.fixed_receiver(frame));
        let Some(receiver) = receiver else {
            return false;
        };
        self.cached_field_write_hit(
            p,
            receiver,
            ins.atom_index(),
            self.read(frame, ins.register_a()),
            ins.cache_site_index(),
        )
    }

    /// A field cache hit reads a data slot, and an array's length is an own data property:
    /// neither allocates nor throws. Anything else takes the general path. `this` is a base
    /// once the activation fixed it, as for `SetThisField`.
    #[inline]
    fn fast_get_field(&mut self, p: &ResidualProgram, frame: usize, ins: WideInstruction) -> bool {
        if ins.result_flags() != 0 {
            return false;
        }
        let Some(crate::bytecode::FieldLookup::Atom {
            atom,
            base,
            cache_site,
        }) = ins.field_lookup()
        else {
            return false;
        };
        let object = match base.register_index() {
            Some(register) => Some(self.read(frame, register)),
            // A local base (`FieldBase::local`) is the general path's read.
            None if base.local_index().is_some() => None,
            None => self.fixed_receiver(frame),
        };
        let Some(object) = object else {
            return false;
        };
        let value = match self.cached_field_hit(p, object, cache_site) {
            crate::vm::object::FieldCacheProbe::Hit(value) => Some(value),
            crate::vm::object::FieldCacheProbe::Ineligible => self.array_length_field(object, atom),
            crate::vm::object::FieldCacheProbe::OrdinaryMiss => None,
        };
        self.write_produced(frame, ins.result_register(), value)
    }

    /// Number arithmetic, equality decided without conversion, Number increments and
    /// conversions of Numbers: none runs guest code, allocates or throws.
    #[inline]
    fn fast_number_op(&mut self, frame: usize, arm: FrameArm, ins: WideInstruction) -> bool {
        match arm {
            FrameArm::Binary | FrameArm::NumericArith => {
                self.fast_number_binary(frame, ins)
                    || (arm == FrameArm::Binary && self.fast_inert_equality(frame, ins))
            }
            FrameArm::IncDec => {
                let Some(value) = crate::vm::dispatch::number_increment(
                    self.read(frame, ins.register_b()),
                    ins.boolean_flag().expect("validated boolean immediate"),
                ) else {
                    return false;
                };
                self.note_int_update(self.read(frame, ins.register_b()), value);
                self.write(frame, ins.result_register(), value);
                true
            }
            FrameArm::ToNumeric => {
                if self.read(frame, ins.register_b()).as_number().is_none() {
                    return false;
                }
                self.write(
                    frame,
                    ins.result_register(),
                    self.read(frame, ins.register_b()),
                );
                true
            }
            _ => false,
        }
    }

    /// Number arithmetic on register or constant operands.
    #[inline]
    fn fast_number_binary(&mut self, frame: usize, ins: WideInstruction) -> bool {
        if ins.returns_from_frame() {
            return false;
        }
        let Some((left, right)) = self.inert_operands(frame, ins) else {
            return false;
        };
        let Some(value) = self.number_binary(ins.binary_operator(), left, right) else {
            return false;
        };
        self.core.profile.binary(
            ins.binary_operator() as usize,
            ins.operand_b().0,
            ins.operand_c().0,
        );
        if let Some(local) = ins.numeric_local_target() {
            self.call_stack.frames[frame].locals[usize::from(local)] = value;
            self.core.profile.virtual_opcode(
                self.call_stack.frames[frame].program.raw(),
                crate::staged::STORE_LOCAL_PLAIN_ROW as usize,
            );
        } else {
            self.write(frame, ins.result_register(), value);
        }
        true
    }

    /// Equality decided without conversion, or instanceof reduced to a prototype walk.
    #[inline]
    fn fast_inert_equality(&mut self, frame: usize, ins: WideInstruction) -> bool {
        if ins.returns_from_frame() || ins.numeric_local_target().is_some() {
            return false;
        }
        let Some((left, right)) = self.inert_operands(frame, ins) else {
            return false;
        };
        let operator = ins.binary_operator();
        let Some(equal) = self
            .identity_equality(operator, left, right)
            .or_else(|| self.instanceof_truthy(operator, left, right))
        else {
            return false;
        };
        self.write(
            frame,
            ins.result_register(),
            if equal { Value::TRUE } else { Value::FALSE },
        );
        true
    }

    /// `ins`'s second and third operands where both are inert (`inert_operand`).
    #[inline]
    fn inert_operands(&self, frame: usize, ins: WideInstruction) -> Option<(Value, Value)> {
        self.inert_operand(frame, ins.operand_b())
            .zip(self.inert_operand(frame, ins.operand_c()))
    }

    /// The receiver the activation of `frame` fixed (`Frame::fixed_this`).
    #[inline]
    fn fixed_receiver(&self, frame: usize) -> Option<Value> {
        self.call_stack.frames[frame]
            .fixed_this
            .then(|| self.call_stack.frames[frame].this)
    }

    /// Writes the value a fast arm produced to `register`; whether it produced one.
    #[inline]
    fn write_produced(&mut self, frame: usize, register: Register, value: Option<Value>) -> bool {
        let Some(value) = value else {
            return false;
        };
        self.write(frame, register, value);
        true
    }
}
