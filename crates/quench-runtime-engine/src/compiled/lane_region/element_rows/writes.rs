use super::*;

impl Lowering<'_, '_> {
    /// An element store. A Number into a writable hoisted array goes through its view: its row
    /// replaces a present element in place and, where no miss was recorded at the site, leaves
    /// at the miss (`ElementFrame::index_set_host`); a site that missed plans the helper arm
    /// (`dense_element_write`). Any other store is the row, which replaces a present element in
    /// place and otherwise takes the VM's store, which may add the element and so retires every view. A key that is a string names a
    /// property, which the element store never makes: it leaves for the interpreter.
    pub(in super::super) fn element_write(
        &mut self,
        state: &mut State,
        (pc, instruction): (usize, WideInstruction),
        (value, base, key): (Register, Register, Register),
    ) -> bool {
        let key_type = state.values[usize::from(key)].value.ty;
        if key_type != Type::NEVER
            && key_type.is_subtype(Type::language(quench_runtime::ValueType::String))
        {
            self.exit(state, pc as u32);
            return false;
        }
        let exit = self.guard_exit_for(state, pc as u32, ExitFact::Element);
        let number = state.values[usize::from(value)]
            .value
            .ty
            .is_subtype(Type::NUMBER);
        // A reference is stored through a hoisted dense view too, past its barrier gate (`store_gate`);
        // a typed view takes a Number alone.
        let array = self
            .loop_array(pc, Some(base))
            .filter(|array| array.writable && (number || array.views == ElementViews::Dense));
        let keeps_typed = array.is_none() && self.typed_only_at(pc);
        match array {
            Some(array) if array.views == ElementViews::Dense && self.flow.left_here => {
                self.dense_element_write(state, array, pc as u32, instruction, number, exit)
            }
            held => self.write_row(state, (pc, instruction), (value, base, key), held, exit),
        }
        // A typed-only store calls no VM store (`typed_only`), so no typed view moved.
        forget_after_store(state, keeps_typed);
        true
    }
}
