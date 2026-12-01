use super::*;

impl Lowering<'_, '_> {
    /// The view of the typed array in `register` of kind `kind` (for stores where `writable`) an earlier access proved
    /// (`Proofs::typed`). A view kept past an instruction that may change one (`keep_typed_views`) is the same view
    /// where the code holds views (`StableHold::hold_views`): one invalidation read answers for every kept view, else
    /// the kept views go and the access proves its view again.
    pub(crate) fn typed_view_of(
        &mut self,
        state: &mut State,
        (register, kind, writable): (Register, quench_runtime::tier_surface::TypedArrayKind, bool),
        exit: ir::Block,
    ) -> Option<TypedProof> {
        let proof = state
            .proofs
            .typed
            .iter()
            .find(|view| {
                view.register == register && view.kind == kind && (view.writable || !writable)
            })
            .copied()?;
        if !proof.kept {
            return Some(proof);
        }
        let held = self.hold_kept_views(state, exit);
        held.then_some(TypedProof {
            kept: false,
            ..proof
        })
    }
}
