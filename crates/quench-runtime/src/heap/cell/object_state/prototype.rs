//! Prototype lookup state: an object used as a prototype, and its lookup's preparation.

use super::*;

impl Object {
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn was_used_as_prototype(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .is_some_and(|rare| rare.prototype_lookup != PrototypeLookupState::Ordinary)
    }

    #[quench_macros::test_visible]
    pub(crate) fn mark_as_prototype(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        if !self.was_used_as_prototype(extras) {
            // A prototype's elements answer its dependents' reads: no proof replaces them.
            super::super::array_proofs::retire_array_storage_proofs();
            self.note_global_layout_change(extras);
            self.rare_mut(extras, elements).prototype_lookup = PrototypeLookupState::Setup;
            self.mark_element_fact(
                extras,
                elements,
                ElementFacts::PROTOTYPE | ElementFacts::OBSERVED_VALUES,
            );
        }
    }

    pub(crate) fn prototype_lookup_ready(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .is_some_and(|rare| rare.prototype_lookup == PrototypeLookupState::Ready)
    }

    pub(crate) fn prepare_prototype_lookup(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        if self.was_used_as_prototype(extras) {
            self.rare_mut(extras, elements).prototype_lookup = PrototypeLookupState::Ready;
        }
    }

}
