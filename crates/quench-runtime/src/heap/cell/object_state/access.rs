//! Access flags: extensibility, exotic access, brand, element facts, frozenness and integrity.

use super::*;

impl Object {
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn is_extensible(&self, extras: &impl ExtrasRead) -> bool {
        self.properties(extras).is_extensible()
    }
    /// Whether a cached add transition (`FieldAddCache`) applies to this object as to the
    /// ordinary object that recorded it: it is extensible, and no arguments object or module
    /// namespace, whose exotic own properties its shape does not describe.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn admits_cached_add(&self, extras: &impl ExtrasRead) -> bool {
        self.is_extensible(extras) && !self.has_exotic_access()
    }
    /// Whether the object's property access is not the ordinary one its shape describes: an
    /// arguments object, a module namespace or a proxy's own object. A header bit, so fast
    /// paths need not read the extras (`ObjectBrand`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn has_exotic_access(&self) -> bool {
        self.aux() & crate::value_vec::EXOTIC_ACCESS != 0
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn brand(&self, extras: &impl ExtrasRead) -> ObjectBrand {
        self.rare(extras)
            .map_or(ObjectBrand::Ordinary, |rare| rare.brand)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn element_facts(&self, extras: &impl ExtrasRead) -> ElementFacts {
        self.extras(extras)
            .map_or(ElementFacts(0), |record| ElementFacts(record.element_facts))
    }
    pub(crate) fn mark_element_fact(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, bit: u8) {
        if bit & (ElementFacts::NOT_ORDINARY | ElementFacts::PROTOTYPE) != 0 {
            crate::code_dependencies::retire_integrity();
        }
        self.extras_mut(extras, elements).element_facts |= bit;
    }
    #[inline]
    pub(crate) fn is_frozen(&self, extras: &impl ExtrasRead) -> bool {
        self.properties(extras).is_frozen()
    }
    /// The raw integrity write; `Mutation::set_integrity` notifies first.
    pub(in crate::heap) fn set_integrity(&mut self, integrity: Integrity) {
        crate::code_dependencies::retire_integrity();
        let mut properties = ValueVec::from_parts(self.meta() & VALUE_VEC_INTEGRITY_BITS, 0);
        match integrity {
            Integrity::Extensible(value) => properties.set_extensible(value),
            Integrity::Frozen(value) => properties.set_frozen(value),
        }
        self.set_meta((self.meta() & !VALUE_VEC_INTEGRITY_BITS) | properties.into_parts().0);
    }

}
