use super::*;

impl Lowering<'_, '_> {
    /// A plain read of a field of a kept receiver: the field's kept value.
    pub(crate) fn virtual_field(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        if instruction.result_flags() != 0 || instruction.writes_current_this() {
            return None;
        }
        let base = self.field_base(pc, instruction)?.register_index()?;
        let kept = state.virtuals.iter().find(|kept| kept.register == base)?;
        let (parts, sink) = self.field_chain(instruction)?;
        let [(atom, _)] = parts[..] else { return None };
        if sink.is_some() {
            return None;
        }
        let (_, variable, constant, ty) = *kept.fields.iter().find(|(name, ..)| *name == atom)?;
        let value = match variable {
            Some(variable) => self.builder.use_var(variable),
            None => self.raw_const(Lane::I64, constant.to_bits() as i64),
        };
        let result = instruction.result_register();
        self.define(
            state,
            result,
            value,
            RegisterFact::definition(ty, Representation::Tagged),
        );
        // A read into the receiver's own register, as `p = p.y`, ends the receiver there.
        state.virtuals.retain(|kept| kept.register != result);
        Some(true)
    }
}
