use super::*;

impl Lowering<'_, '_> {
    /// Whether the int32 product written to `register` at `pc` is read only through its ToInt32, by
    /// a sum or difference as its next instruction whose other operand is another int32 register
    /// (`state`, the facts before `pc`, prove it int32 and the product does not write it), and then
    /// through `truncated_through_sums`. Each added int32 keeps the chain's sums exact in binary64
    /// as an int32 constant does, so the wrapping product and sum give the low 32 bits of the
    /// exact sum: its ToInt32, as `(a * 3 + i) | 0` (`int_mul`).
    pub(crate) fn truncated_through_int32_sum(
        &self,
        state: &State,
        pc: usize,
        register: Register,
    ) -> bool {
        let Some(next) = self.wrapping_sum_after(pc, register) else {
            return false;
        };
        let at = pc + 1;
        let int32_register = |operand: Operand| {
            operand
                .register_index()
                .filter(|other| *other != register)
                .is_some_and(|other| {
                    state.values[usize::from(other)]
                        .value
                        .ty
                        .is_subtype(Type::INT32)
                })
        };
        if !pairs_register(
            register,
            (next.operand_b(), next.operand_c()),
            int32_register,
        ) || !(next.result_register() == register || self.dead_after(at, register))
        {
            return false;
        }
        self.truncated_through_sums(at, next.result_register())
    }
}
