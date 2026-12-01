use super::*;

impl<'a, 'f> Lowering<'a, 'f> {
    /// One live register conformed to `target`'s fact `ty`; whether the edge still reaches it.
    pub(in super::super) fn conform_register(
        &mut self,
        state: &mut State,
        target: usize,
        register: Register,
        ty: Type,
    ) -> bool {
        let index = usize::from(register);
        let held = state.values[index].value.representation;
        match number_domains::target_representation(ty) {
            Representation::Int32 if held != Representation::Int32 => {
                let exit = self.guard_exit(state, target as u32);
                self.int(state, register, exit);
            }
            Representation::Float64 if held != Representation::Float64 => {
                let exit = self.guard_exit(state, target as u32);
                let number = self.number(state, register, exit);
                let variable = self.float_var(index);
                self.builder.def_var(variable, number);
            }
            Representation::Tagged => {
                self.tagged(state, register);
            }
            Representation::Int32 | Representation::Int64 | Representation::Float64 => {}
        }
        self.conform_object(state, target, register, ty);
        self.conform_language(state, target, register, ty);
        // A fact this edge does not prove and cannot guard leaves at the target, exactly:
        // the edge loses native code, never the body (AGENTS.md, check once).
        if self.proves(state, register, ty, target) {
            return true;
        }
        let exit = self.guard_exit(state, target as u32);
        self.goto(exit, &[]);
        let unreached = self.builder.create_block();
        self.builder.switch_to_block(unreached);
        false
    }
}
