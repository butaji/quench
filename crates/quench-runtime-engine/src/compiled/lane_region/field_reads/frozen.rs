use super::*;

impl Lowering<'_, '_> {
    pub(crate) fn fold_frozen_field(
        &mut self,
        state: &mut State,
        read: (quench_runtime::bytecode::FieldBase, FieldLookup),
        first: (Atom, u16),
        destination: Register,
        exit: ir::Block,
    ) -> bool {
        if !self
            .division()
            .folds(quench_runtime::staged::division::FROZEN_FIELD)
        {
            return false;
        }
        let Some(expected) = self
            .inputs
            .vm
            .frozen_fields
            .and_then(|fields| fields.get(&first.0))
            .copied()
        else {
            return false;
        };
        let Some(actual) = self.field_value(state, read, &[first], HeldRead::default(), exit)
        else {
            return false;
        };
        let same = self.is_identity(actual, expected);
        emit_js_guard(&mut self.builder, same, exit);
        let value = self.identity_constant(expected);
        self.define(
            state,
            destination,
            value,
            RegisterFact::definition(Type::immediate(expected), Representation::Tagged),
        );
        true
    }
}
