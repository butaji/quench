//! Element facts of an object: its ordinary elements, indexed and length descriptors, sparse elements and side descriptors.

use super::*;

impl Object {
    /// Whether the object's elements are ordinary and all dense, as `dense_array_length`
    /// needs them: it is extensible and not frozen, and holds no indexed or `length`
    /// descriptor, no arguments mapping and never held sparse elements
    /// (`mark_sparse_elements`, which every sparse write makes). Read from the header bits
    /// and one mask of the extras' element facts.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn holds_ordinary_elements(&self, extras: &impl ExtrasRead) -> bool {
        self.meta() & VALUE_VEC_INTEGRITY_BITS == 0
            && !self.has_exotic_access()
            && !self.element_facts(extras).has(ElementFacts::NOT_ORDINARY)
    }
    #[inline]
    pub fn is_arguments_object(&self, extras: &impl ExtrasRead) -> bool {
        self.brand(extras) == ObjectBrand::Arguments
    }
    #[inline]
    pub(crate) fn has_indexed_descriptors(&self, extras: &impl ExtrasRead) -> bool {
        self.element_facts(extras)
            .has(ElementFacts::INDEXED_DESCRIPTORS)
    }
    pub(crate) fn mark_indexed_descriptors(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.note_prototype_layout_change(extras);
        super::super::array_proofs::retire_array_storage_proofs();
        self.mark_element_fact(extras, elements, ElementFacts::INDEXED_DESCRIPTORS);
    }
    /// Whether the object ever held sparse elements (`mark_sparse_elements`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn has_sparse_elements(&self, extras: &impl ExtrasRead) -> bool {
        self.element_facts(extras)
            .has(ElementFacts::SPARSE_ELEMENTS)
    }
    pub(crate) fn mark_sparse_elements(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.mark_element_fact(extras, elements, ElementFacts::SPARSE_ELEMENTS);
    }
    pub(crate) fn has_length_descriptor(&self, extras: &impl ExtrasRead) -> bool {
        self.element_facts(extras)
            .has(ElementFacts::LENGTH_DESCRIPTOR)
    }
    pub(crate) fn mark_length_descriptor(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.mark_element_fact(extras, elements, ElementFacts::LENGTH_DESCRIPTOR);
    }
    /// Whether the VM's descriptor table may hold an entry for this object: lookups of an
    /// object without one need not probe the table.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn has_side_descriptors(&self, extras: &impl ExtrasRead) -> bool {
        self.element_facts(extras)
            .has(ElementFacts::SIDE_DESCRIPTORS)
    }
    /// A prototype's side descriptors can name keys its shape lacks, which retires the
    /// proofs (held on its layout) that found them absent.
    pub(crate) fn mark_side_descriptors(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.note_prototype_layout_change(extras);
        self.mark_element_fact(extras, elements, ElementFacts::SIDE_DESCRIPTORS);
    }

}
