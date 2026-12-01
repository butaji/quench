//! The typed views a loop's hoisted array reads prove, for the registers they read.

use super::*;

impl Lowering<'_, '_> {
    /// Records the typed view the hoist of an array holds in `variables` as the proof of its register.
    pub(super) fn record_typed_proof(
        &mut self,
        state: &mut State,
        (register, native): (Register, NativeKind),
        writable: bool,
        variables: ArrayVariables,
    ) {
        let (values, length) = (
            self.builder.use_var(variables.values),
            self.builder.use_var(variables.length),
        );
        state.proofs.typed.retain(|view| view.register != register);
        state.proofs.typed.push(TypedProof {
            register,
            kind: native.kind,
            values,
            length,
            writable,
            kept: false,
        });
    }
}
