use super::*;

impl Lowering<'_, '_> {
    /// The candidate callee `target`'s match against the loaded `value`, and the type that an admitted match gives.
    pub(super) fn candidate_callee(
        &mut self,
        value: ir::Value,
        target: CallTarget,
    ) -> (ir::Value, Type) {
        match target.callee {
            CalleeBinding::Function => (
                self.function_binding(value, target.function),
                Type::function_body(target.function),
            ),
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } => (
                self.is_identity(value, identity),
                Type::function(identity).expect("admitted callee locator"),
            ),
        }
    }
}
