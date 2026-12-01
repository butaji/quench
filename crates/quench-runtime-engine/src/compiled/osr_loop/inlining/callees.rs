use super::*;

impl<'c, 'a> Emission<'c, 'a> {
    /// A callee instruction as the region runs it (`unfold::into`): a fused read stored into a `this` field as its
    /// parts, a capture read as the entry's snapshot of it.
    pub(in super::super) fn callee_instruction(
        &mut self,
        view: &CallView<'_, 'a>,
        callee_pc: usize,
        instruction: WideInstruction,
    ) -> Option<()> {
        let origin = Origin::Inlined {
            frame: view.index,
            pc: callee_pc as u32,
        };
        let set = view.frame_mask(callee_pc)?;
        let parts = self.callee_parts(instruction);
        let register = |register: Register| view.register(register);
        let target = |target: u32| view.target(target);
        let frame = unfold::Frame {
            register: &register,
            this: view.frame.receiver,
            result: view.site.result,
            continuation: view.continuation,
            target: &target,
            completion: unfold::Completion::Always,
        };
        for part in parts {
            let part = if quench_runtime::staged::reads_capture(part.op()) {
                self.callee_capture(view.index, part)?
            } else {
                part
            };
            for out in unfold::into(part, &frame)? {
                self.push(out, origin, set);
            }
        }
        Some(())
    }
}
