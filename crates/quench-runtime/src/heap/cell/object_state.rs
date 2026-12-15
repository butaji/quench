//! The object record's state: its brand, structured-serialization policy, boxed and stack data, and its constant marks.

use quench_rows::ShapeId;

use super::*;
use crate::bitset::BitSet;
use crate::heap::mutation::Integrity;

thread_local! {
    /// Shapes for which a stored layout may be stale. A reset of one heap cannot
    /// restore layout evidence for another heap sharing this thread.
    static LAYOUT_UNSTABLE: std::cell::RefCell<BitSet> = std::cell::RefCell::default();
}

impl Object {
    /// Presence of [[ErrorData]] is the unforgeable Error brand.
    pub(crate) fn error(proto: Value, extras: &mut ExtrasArena, elements: &mut ElementArena,) -> Self {
        let mut object = Self::new(proto);
        object.rare_mut(extras, elements).brand = ObjectBrand::Error;
        object
    }

    /// How structured serialization treats this object.
    pub(crate) fn set_structured_serialization(
        &mut self,
        extras: &mut ExtrasArena, elements: &mut ElementArena,
        policy: StructuredSerialization,
    ) {
        self.rare_mut(extras, elements).structured_serialization = policy;
    }

    pub(crate) fn structured_serialization(&self, extras: &impl ExtrasRead) -> StructuredSerialization {
        self.rare(extras)
            .map_or(StructuredSerialization::Ordinary, |rare| {
                rare.structured_serialization
            })
    }

    pub(crate) fn forbid_structured_transfer(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        self.rare_mut(extras, elements).structured_transfer_forbidden = true;
    }

    pub(crate) fn is_structured_transfer_forbidden(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .is_some_and(|rare| rare.structured_transfer_forbidden)
    }

    pub(crate) fn has_error_data(&self, extras: &impl ExtrasRead) -> bool {
        self.brand(extras) == ObjectBrand::Error
    }

    /// Genuine primitive-wrapper data; guest properties cannot supply this slot.
    #[inline]
    pub(crate) fn boxed_primitive(&self, extras: &impl ExtrasRead) -> Option<Value> {
        self.rare(extras)?.boxed_primitive
    }

    pub(crate) fn set_boxed_primitive(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, value: Value) {
        self.rare_mut(extras, elements).boxed_primitive = Some(value);
    }

    /// A function's creation realm when it is not the main realm (`FunctionRecord::realm_override`).
    pub(crate) fn function_realm_override(&self, extras: &impl ExtrasRead) -> Option<Value> {
        self.rare(extras)?.function_realm
    }

    pub(crate) fn set_function_realm_override(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, realm: Value) {
        self.rare_mut(extras, elements).function_realm = Some(realm);
    }

    pub(crate) fn stack_data<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a StackData> {
        self.rare(extras)?.stack_data.as_ref()
    }

    /// The raw stack-data write; `Mutation::set_stack_data` routes it.
    pub(in crate::heap) fn set_stack_data(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, data: StackData) {
        self.rare_mut(extras, elements).stack_data = Some(data);
    }

    /// Visit internal primitive data, private-name homes and captured stack roots.
    #[inline(always)]
    pub(crate) fn visit_extras_roots(&self, extras: &impl ExtrasRead, visit: impl FnMut(Value)) {
        if self.has_extras() {
            self.visit_extras_values(extras, visit)
        }
    }

    #[inline(never)]
    fn visit_extras_values(&self, extras: &impl ExtrasRead, mut visit: impl FnMut(Value)) {
        let Some(rare) = self.rare(extras) else {
            return;
        };
        if let Some(value) = rare.boxed_primitive {
            visit(value);
        }
        if let Some(realm) = rare.function_realm {
            visit(realm);
        }
        if let Some(ref value_keys) = rare.value_keys {
            value_keys.visit_roots(&mut visit);
        }
        match rare.stack_data.as_ref() {
            Some(StackData::Captured { records, .. }) => {
                for record in records {
                    record.visit_roots(&mut visit);
                }
            }
            Some(StackData::CallSite(record)) => {
                record.visit_roots(&mut visit);
            }
            Some(StackData::Formatted(value)) => visit(*value),
            None => {}
        }
        for &value in rare.sparse.iter().flat_map(|sparse| sparse.values.values()) {
            visit(value);
        }
    }

    #[inline]
    pub(crate) fn has_value_keys(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .and_then(|rare| rare.value_keys.as_deref())
            .is_some_and(|map| !map.is_empty())
    }

    #[inline]
    pub(crate) fn descriptor_hooks(&self, extras: &impl ExtrasRead) -> Option<DescriptorHooks> {
        self.rare(extras)?.descriptor_hooks
    }

    pub(crate) fn set_descriptor_hooks(
        &mut self,
        extras: &mut ExtrasArena, elements: &mut ElementArena,
        hooks: DescriptorHooks,
    ) {
        self.rare_mut(extras, elements).descriptor_hooks = Some(hooks);
    }

    pub(crate) fn drop_descriptor_hooks(&mut self, extras: &mut ExtrasArena) {
        if let Some(rare) = self.rare_existing_mut(extras) {
            rare.descriptor_hooks = None;
        }
    }

    #[inline]
    pub(crate) fn value_key_get(&self, extras: &impl ExtrasRead, norm: NormalizedKey) -> Option<Value> {
        self.rare(extras)?.value_keys.as_deref()?.get(norm)
    }

    pub(crate) fn value_key_set(
        &mut self,
        extras: &mut ExtrasArena, elements: &mut ElementArena,
        norm: NormalizedKey,
        key: Value,
        value: Value,
    ) {
        if value.is_undefined() || value.is_deleted() {
            if let Some(map) = self
                .rare_existing_mut(extras)
                .and_then(|rare| rare.value_keys.as_deref_mut())
            {
                map.remove(norm);
            }
            return;
        }
        let rare = self.rare_mut(extras, elements);
        rare.value_keys
            .get_or_insert_with(Box::default)
            .set(norm, key, value);
    }

    pub(crate) fn value_key_first(&self, extras: &impl ExtrasRead) -> Option<(Value, Value)> {
        self.rare(extras)?.value_keys.as_deref()?.first_live()
    }

    pub(crate) fn value_key_next(
        &self,
        extras: &impl ExtrasRead,
        norm: NormalizedKey,
    ) -> Result<Option<(Value, Value)>, ()> {
        let Some(map) = self
            .rare(extras)
            .and_then(|rare| rare.value_keys.as_deref())
        else {
            return Err(());
        };
        map.next_after(norm)
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn was_used_as_prototype(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .is_some_and(|rare| rare.prototype_lookup != PrototypeLookupState::Ordinary)
    }

    #[quench_macros::test_visible]
    pub(crate) fn mark_as_prototype(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        if !self.was_used_as_prototype(extras) {
            // A prototype's elements answer its dependents' reads: no proof replaces them.
            super::array_proofs::retire_array_storage_proofs();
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

    pub(crate) fn prepare_prototype_lookup(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        if self.was_used_as_prototype(extras) {
            self.rare_mut(extras, elements).prototype_lookup = PrototypeLookupState::Ready;
        }
    }

    #[inline]
    pub fn shape(&self) -> u32 {
        ValueVec::from_parts(0, self.aux()).auxiliary()
    }
    /// The shape with its dictionary and exotic bits (`ValueVec::exact_auxiliary`): a cache
    /// entry, which records only shapes, matches it exactly when it matches the shape of an
    /// ordinary object outside dictionary storage.
    #[inline(always)]
    pub fn exact_shape(&self) -> u32 {
        ValueVec::from_parts(0, self.aux()).exact_auxiliary()
    }
    /// The shape with its exotic bit and without its dictionary bit: a recorded shape
    /// matches it exactly when it matches the shape of an ordinary object, in whatever
    /// storage (`ValueVec::EXOTIC_ACCESS`).
    #[inline(always)]
    pub(crate) fn ordinary_shape(&self) -> u32 {
        self.aux()
            & !(crate::value_vec::DICTIONARY_STORAGE
                | crate::value_vec::STORAGE_FORM
                | crate::value_vec::CONSTANT_FORM)
    }

    /// An in-place layout change (prototype, integrity, storage, mark or extras).
    #[inline(always)]
    pub(in crate::heap) fn note_shape_layout_change(&self) {
        Self::retire_shape_layout(self.shape());
    }

    /// Both shape departures and in-place changes invalidate a stored layout.
    /// Withdraw the fact before notifying readers, including any active frames.
    pub(crate) fn retire_shape_layout(shape: ShapeId) {
        LAYOUT_UNSTABLE.with(|set| {
            set.borrow_mut().insert_growing(shape.index());
        });
        crate::code_dependencies::retire(crate::code_dependencies::space::SHAPE, shape);
    }

    pub(crate) fn layout_unstable(shape: ShapeId) -> bool {
        LAYOUT_UNSTABLE.with(|set| set.borrow().contains(shape.index()))
    }

    /// Whether code holds this object's values as constants (`value_vec::CONSTANT_FORM`).
    #[inline(always)]
    pub(crate) fn holds_constant_mark(&self) -> bool {
        self.aux() & crate::value_vec::CONSTANT_FORM != 0
    }

    /// Marks this object's values as held by code (`value_vec::CONSTANT_FORM`): until the bit
    /// clears, every raw-word guard misses it and its stores go through the VM, which clears
    /// it (`note_constant_write`). The caller subscribes its reader under `exact_shape`, which
    /// the mark leaves unchanged.
    pub(crate) fn mark_constant(&mut self) {
        if !self.holds_constant_mark() {
            self.note_shape_layout_change();
        }
        self.set_aux(self.aux() | crate::value_vec::CONSTANT_FORM);
    }

    /// A write to one of this object's values, or a change of its layout or storage: where
    /// code holds its values (`holds_constant_mark`), that code retires, by the object's exact
    /// shape as it subscribed (`hold_values`), and the mark clears, so later stores
    /// take every fast path again. One test of the header word otherwise.
    #[inline(always)]
    pub(crate) fn note_constant_write(&mut self) {
        if self.holds_constant_mark() {
            self.clear_constant_mark();
        }
    }

    #[inline(never)]
    pub(super) fn clear_constant_mark(&mut self) {
        prototype_values::retire(self.exact_shape());
        self.note_shape_layout_change();
        self.set_aux(self.aux() & !crate::value_vec::CONSTANT_FORM);
    }
    #[inline(always)]
    pub(crate) fn set_shape(
        &mut self,
        shape: ShapeId,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
    ) {
        self.note_constant_write();
        arena.note_shape_transition(self.shape(), shape);
        if self.was_used_as_prototype(extras) {
            arena.note_prototype_shape_mutation();
        }
        self.note_prototype_layout_change(extras);
        self.note_global_layout_change(extras);
        self.renumber_shape(shape);
    }
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn is_extensible(&self, extras: &impl ExtrasRead) -> bool {
        self.properties(extras).is_extensible()
    }
    /// Whether a cached add transition (`FieldAddCache`) applies to this object as to the
    /// ordinary object that recorded it: it is extensible, and no arguments object or module
    /// namespace, whose exotic own properties its shape does not describe.
    #[inline(always)]
    pub(crate) fn admits_cached_add(&self, extras: &impl ExtrasRead) -> bool {
        self.is_extensible(extras) && !self.has_exotic_access()
    }
    /// Whether the object's property access is not the ordinary one its shape describes: an
    /// arguments object, a module namespace or a proxy's own object. A header bit, so fast
    /// paths need not read the extras (`ObjectBrand`).
    #[inline(always)]
    pub(crate) fn has_exotic_access(&self) -> bool {
        self.aux() & crate::value_vec::EXOTIC_ACCESS != 0
    }
    #[inline(always)]
    pub(crate) fn brand(&self, extras: &impl ExtrasRead) -> ObjectBrand {
        self.rare(extras)
            .map_or(ObjectBrand::Ordinary, |rare| rare.brand)
    }
    #[inline(always)]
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
    #[inline]
    pub(crate) fn arguments_map<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a BitSet> {
        self.rare(extras)?.arguments_map.as_ref()
    }
    pub(crate) fn arguments_map_mut<'a>(&'a mut self, extras: &'a mut ExtrasArena) -> Option<&'a mut BitSet> {
        self.rare_existing_mut(extras)?.arguments_map.as_mut()
    }
    pub(crate) fn window_depth(&self, extras: &impl ExtrasRead) -> Option<usize> {
        self.rare(extras)?.window_depth.map(|depth| depth as usize)
    }
    /// The raw window-depth write; `Mutation::set_window_depth` routes it. No cached proof reads it:
    /// `LaneStack::window_parameter` checks the depth's activation against the object on each use.
    pub(in crate::heap) fn set_window_depth(&mut self, extras: &mut ExtrasArena, depth: usize) {
        if let Some(rare) = self.rare_existing_mut(extras) {
            rare.window_depth = u32::try_from(depth).ok();
        }
    }
    /// The parameter argument `index` aliases, which is `index` itself while it stays mapped.
    pub(crate) fn mapped_argument_slot(&self, extras: &impl ExtrasRead, index: usize) -> Option<usize> {
        self.arguments_map(extras)?.contains(index).then_some(index)
    }
    /// Maps the first `count` arguments to the parameters of the same index.
    pub(crate) fn set_arguments_map(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, count: usize) {
        super::array_proofs::retire_array_storage_proofs();
        crate::code_dependencies::retire_integrity();
        self.rare_mut(extras, elements).arguments_map = Some(BitSet::from_fn(count, |_| true));
    }
    pub(crate) fn set_arguments_object(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        crate::code_dependencies::retire_integrity();
        self.rare_mut(extras, elements).brand = ObjectBrand::Arguments;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }
    /// Whether the object's elements are ordinary and all dense, as `dense_array_length`
    /// needs them: it is extensible and not frozen, and holds no indexed or `length`
    /// descriptor, no arguments mapping and never held sparse elements
    /// (`mark_sparse_elements`, which every sparse write makes). Read from the header bits
    /// and one mask of the extras' element facts.
    #[inline(always)]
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
        super::array_proofs::retire_array_storage_proofs();
        self.mark_element_fact(extras, elements, ElementFacts::INDEXED_DESCRIPTORS);
    }
    /// Whether the object ever held sparse elements (`mark_sparse_elements`).
    #[inline(always)]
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
    #[inline(always)]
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
    pub(crate) fn is_raw_json(&self, extras: &impl ExtrasRead) -> bool {
        self.brand(extras) == ObjectBrand::RawJson
    }
    pub(crate) fn set_raw_json(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        self.rare_mut(extras, elements).brand = ObjectBrand::RawJson;
    }

    pub(crate) fn external_address(&self, extras: &impl ExtrasRead) -> Option<usize> {
        self.rare(extras)?.external_address
    }
    pub(crate) fn set_external_address(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, address: usize) {
        let extras = self.rare_mut(extras, elements);
        extras.external_address = Some(address);
        extras.structured_serialization = StructuredSerialization::Forbidden;
    }

    /// A namespace is exotic (`set_module_namespace`), so the flag in the object's own word
    /// rules out every other object without reading its extras.
    #[inline(always)]
    pub fn is_module_namespace(&self, extras: &impl ExtrasRead) -> bool {
        self.has_exotic_access() && self.brand(extras) == ObjectBrand::ModuleNamespace
    }
    /// A proxy's own object: the handler answers every access, so no shape a cache records
    /// may match it.
    pub(crate) fn proxy(proto: Value) -> Self {
        let mut object = Self::new(proto);
        object.set_aux(object.aux() | crate::value_vec::EXOTIC_ACCESS);
        object
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_namespace(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena,) {
        self.rare_mut(extras, elements).brand = ObjectBrand::ModuleNamespace;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }
    pub(crate) fn module_bindings<'a>(&'a self, extras: &'a impl ExtrasRead) -> &'a [(Atom, ProgramId, u16)] {
        self.rare(extras).map_or(&[], |rare| &rare.module_bindings)
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_bindings(
        &mut self,
        extras: &mut ExtrasArena, elements: &mut ElementArena,
        bindings: Vec<(Atom, ProgramId, u16)>,
    ) {
        self.rare_mut(extras, elements).module_bindings = bindings;
    }
    #[inline]
    pub(crate) fn deferred_module<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a crate::ModuleSource> {
        self.rare(extras)?.deferred_module.as_ref()
    }
    pub(crate) fn set_deferred_module(
        &mut self,
        extras: &mut ExtrasArena, elements: &mut ElementArena,
        module: Option<crate::ModuleSource>,
    ) {
        self.rare_mut(extras, elements).deferred_module = module;
    }
    pub(crate) fn allocated_extra_bytes(&self, extras: &impl ExtrasRead) -> usize {
        self.extras(extras)
            .map_or(0, |_| std::mem::size_of::<ExtrasRecord>())
            + self.rare(extras).map_or(0, RareExtras::allocated_bytes)
    }

    pub(crate) fn module_binding(
        &self,
        extras: &impl ExtrasRead,
        atom: Atom,
    ) -> Option<(ProgramId, u16)> {
        self.module_bindings(extras)
            .iter()
            .find_map(|(name, program, slot)| (*name == atom).then_some((*program, *slot)))
    }
}
