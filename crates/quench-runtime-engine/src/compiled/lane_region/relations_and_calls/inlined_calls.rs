use super::*;

impl Lowering<'_, '_> {
    /// The call marker of inlined `frame` (`lane_unit::unit`): its callee is the function
    /// the call's site linked (an identity, compared) or a closure of the statically bound
    /// function (admitted by the VM's binding rule), and its receiver a direct object, which
    /// a plain call binds as `this`; a callee other than this frame's goes to the next
    /// alternative, and anything else leaves at the call, before its effects. The callee's
    /// parameters take the call's arguments and its other registers `undefined`, as its
    /// activation would (`push_passed_in_lane`).
    pub(in super::super) fn inline_call(
        &mut self,
        state: &mut State,
        pc: usize,
        frame: usize,
    ) -> bool {
        let inlined = self.inputs.unit.frames[frame];
        let exit = self.guard_exit(state, pc as u32);
        // An OSR region's callee comes from the entry snapshot: the caller's read is
        // resolved at compile time and dropped, and its register is reused by the loop.
        let callee = match inlined.callee_entry_word {
            Some(word) => self.loop_entry_word(word),
            None => self.tagged(state, inlined.callee_register),
        };
        let callee_index = usize::from(inlined.callee_register);
        let (same, proved) = self.callee_binding(state, (frame, exit), callee);
        if let Some(same) = same {
            self.branch_on_callee(state, inlined.alternative, same, exit);
        }
        if let Some(ty) = proved {
            Self::admit_callee_type(state, callee_index, ty);
        }
        // A forwarded call is the call of the function it forwards to while its native is the one seen.
        if let Some((register, through)) = inlined.function_call {
            let native = self.tagged(state, register);
            let seen = self.is_identity(native, through);
            emit_js_guard(&mut self.builder, seen, exit);
        }
        self.guard_inlined_receiver(state, frame, exit);
        self.bind_inlined_registers(state, inlined);
        true
    }
}
