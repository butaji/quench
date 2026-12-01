use super::*;

impl Lowering<'_, '_> {
    /// The arguments of an admitted scalar call: the context, the callee's capture words, then the
    /// window's parameters, each a number where the entry's signature takes one, else an integer.
    pub(super) fn scalar_arguments(
        &mut self,
        state: &mut State,
        abi: &ScalarAbi,
        window: Register,
        captures: u64,
        miss: ir::Block,
    ) -> smallvec::SmallVec<[ir::Value; ARGUMENT_WORDS]> {
        let mut arguments = smallvec::SmallVec::<[ir::Value; ARGUMENT_WORDS]>::new();
        arguments.push(self.values.context);
        arguments.push(self.reloc(RelocKind::CaptureWords, self.inputs.function_id, captures));
        for index in 0..abi.params() {
            let register = window + index as Register;
            arguments.push(if abi.is_float(index) {
                self.number(state, register, miss)
            } else {
                self.int(state, register, miss)
            });
        }
        arguments
    }
}
