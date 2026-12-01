//! The field a chain's read already holds, from the proofs the lowering keeps.

use super::*;

impl Lowering<'_, '_> {
    /// The field a chain's read already holds in the proofs, if its `field` names one.
    pub(super) fn chain_known_field(
        state: &State,
        field: Option<(Option<Register>, Atom)>,
    ) -> Option<FieldValue> {
        field.and_then(|(owner, atom)| {
            state
                .proofs
                .fields
                .iter()
                .copied()
                .find(|field| field.owner == owner && field.atom == atom)
        })
    }
}
