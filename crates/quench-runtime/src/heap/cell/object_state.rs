//! The object record's state: its brand, structured-serialization policy, boxed and stack data, and its constant marks.

use super::*;
use crate::bitset::BitSet;

impl Object {
    /// Presence of [[ErrorData]] is the unforgeable Error brand.
    pub(crate) fn error(proto: Value) -> Self {
        let mut object = Self::new(proto);
        object.extras_mut().rare_mut().brand = ObjectBrand::Error;
        object
    }

    /// How structured serialization treats this object.
    pub(crate) fn set_structured_serialization(&mut self, policy: StructuredSerialization) {
        self.extras_mut().rare_mut().structured_serialization = policy;
    }

    pub(crate) fn structured_serialization(&self) -> StructuredSerialization {
        self.extras()
            .and_then(ObjectExtras::rare)
            .map_or(StructuredSerialization::Ordinary, |rare| {
                rare.structured_serialization
            })
    }

    pub(crate) fn forbid_structured_transfer(&mut self) {
        self.extras_mut().rare_mut().structured_transfer_forbidden = true;
    }

    pub(crate) fn is_structured_transfer_forbidden(&self) -> bool {
        self.extras()
            .and_then(ObjectExtras::rare)
            .is_some_and(|rare| rare.structured_transfer_forbidden)
    }

    pub(crate) fn has_error_data(&self) -> bool {
        self.brand() == ObjectBrand::Error
    }

    /// Genuine primitive-wrapper data; guest properties cannot supply this slot.
    #[inline]
    pub(crate) fn boxed_primitive(&self) -> Option<Value> {
        self.extras()?.rare()?.boxed_primitive
    }

    pub(crate) fn set_boxed_primitive(&mut self, value: Value) {
        self.extras_mut().rare_mut().boxed_primitive = Some(value);
    }

    /// A function's creation realm when it is not the main realm (`FunctionRecord::realm_override`).
    pub(crate) fn function_realm_override(&self) -> Option<Value> {
        self.extras()?.rare()?.function_realm
    }

    pub(crate) fn set_function_realm_override(&mut self, realm: Value) {
        self.extras_mut().rare_mut().function_realm = Some(realm);
    }

    pub(crate) fn stack_data(&self) -> Option<&StackData> {
        self.extras()?.rare()?.stack_data.as_ref()
    }

    pub(crate) fn set_stack_data(&mut self, data: StackData) {
        self.extras_mut().rare_mut().stack_data = Some(data);
    }

    /// Visit internal primitive data, private-name homes and captured stack roots.
    #[inline(always)]
    pub(crate) fn visit_extras_roots(&self, visit: impl FnMut(Value)) {
        if self.extras_pointer().is_some() {
            self.visit_extras_values(visit)
        }
    }

    #[inline(never)]
    fn visit_extras_values(&self, mut visit: impl FnMut(Value)) {
        let Some(extras) = self.extras() else {
            return;
        };
        if let Some(descriptor) = extras.meta_descriptor {
            visit(descriptor);
        }
        let Some(extras) = extras.rare() else {
            return;
        };
        if let Some(value) = extras.boxed_primitive {
            visit(value);
        }
        if let Some(realm) = extras.function_realm {
            visit(realm);
        }
        if let Some(ref value_keys) = extras.value_keys {
            value_keys.visit_roots(&mut visit);
        }
        match extras.stack_data.as_ref() {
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
        for &value in extras
            .sparse
            .iter()
            .flat_map(|sparse| sparse.values.values())
        {
            visit(value);
        }
    }

    #[inline]
    pub(crate) fn has_value_keys(&self) -> bool {
        self.extras()
            .and_then(ObjectExtras::rare)
            .and_then(|rare| rare.value_keys.as_deref())
            .is_some_and(|map| !map.is_empty())
    }

    /// Whether the layout names this object's metatable as its prototype (`PROTO_METATABLE`).
    #[inline(always)]
    fn prototype_is_metatable(&self) -> bool {
        self.meta() & OBJECT_ARRAY == 0 && self.aux() & PROTO_METATABLE != 0
    }

    #[inline]
    pub(crate) fn has_meta_descriptor(&self) -> bool {
        self.prototype_is_metatable()
            || self
                .extras()
                .is_some_and(|extras| extras.meta_descriptor.is_some())
    }

    #[inline]
    pub(crate) fn meta_descriptor(&self) -> Option<Value> {
        if self.prototype_is_metatable() {
            return Some(self.proto());
        }
        self.extras()?.meta_descriptor
    }

    /// Makes `descriptor` the metatable this object keeps of its own (in its extras), or clears
    /// it. A clear allocates no extras.
    pub(crate) fn set_meta_descriptor(&mut self, descriptor: Option<Value>) {
        self.clear_prototype_metatable();
        if descriptor.is_none() && self.extras_pointer().is_none() {
            return;
        }
        self.extras_mut().meta_descriptor = descriptor;
    }

    /// Makes the prototype, which the caller has set to the metatable, this object's metatable:
    /// a fact of its layout, kept in no extras. Arrays keep theirs in extras
    /// (`set_meta_descriptor`), since their auxiliary bit is `DENSE_ORIGIN_ONE`.
    pub(crate) fn set_prototype_metatable(&mut self) -> bool {
        if self.meta() & OBJECT_ARRAY != 0 {
            return false;
        }
        if let Some(extras) = self.extras_pointer() {
            // SAFETY: owned by this object, and `&mut self` makes the borrow unique.
            unsafe { (*extras).meta_descriptor = None };
        }
        self.set_aux(self.aux() | PROTO_METATABLE);
        true
    }

    /// Moves a metatable the layout names into the extras, before the prototype that named it
    /// changes (`set_proto`).
    #[inline(always)]
    pub(super) fn keep_metatable_apart_from_prototype(&mut self) {
        if self.prototype_is_metatable() {
            let descriptor = self.proto();
            self.clear_prototype_metatable();
            self.extras_mut().meta_descriptor = Some(descriptor);
        }
    }

    #[inline(always)]
    fn clear_prototype_metatable(&mut self) {
        if self.prototype_is_metatable() {
            self.set_aux(self.aux() & !PROTO_METATABLE);
        }
    }

    #[inline]
    pub(crate) fn is_meta_descriptor(&self) -> bool {
        self.extras()
            .is_some_and(|extras| extras.is_meta_descriptor)
    }

    pub(crate) fn mark_as_meta_descriptor(&mut self) {
        self.extras_mut().is_meta_descriptor = true;
    }

    #[inline]
    pub(crate) fn descriptor_hooks(&self) -> Option<DescriptorHooks> {
        self.extras()?.rare()?.descriptor_hooks
    }

    pub(crate) fn set_descriptor_hooks(&mut self, hooks: DescriptorHooks) {
        self.extras_mut().rare_mut().descriptor_hooks = Some(hooks);
    }

    pub(crate) fn drop_descriptor_hooks(&mut self) {
        if let Some(rare) = self
            .extras_mut_existing()
            .and_then(ObjectExtras::rare_mut_existing)
        {
            rare.descriptor_hooks = None;
        }
    }

    #[inline]
    pub(crate) fn value_key_get(&self, norm: NormalizedKey) -> Option<Value> {
        self.extras()?.rare()?.value_keys.as_deref()?.get(norm)
    }

    pub(crate) fn value_key_set(&mut self, norm: NormalizedKey, key: Value, value: Value) {
        if value.is_undefined() || value.is_deleted() {
            if let Some(map) = self
                .extras_mut_existing()
                .and_then(ObjectExtras::rare_mut_existing)
                .and_then(|rare| rare.value_keys.as_deref_mut())
            {
                map.remove(norm);
            }
            return;
        }
        let rare = self.extras_mut().rare_mut();
        rare.value_keys
            .get_or_insert_with(Box::default)
            .set(norm, key, value);
    }

    pub(crate) fn value_key_first(&self) -> Option<(Value, Value)> {
        self.extras()?.rare()?.value_keys.as_deref()?.first_live()
    }

    pub(crate) fn value_key_next(&self, norm: NormalizedKey) -> Result<Option<(Value, Value)>, ()> {
        let Some(map) = self
            .extras()
            .and_then(ObjectExtras::rare)
            .and_then(|rare| rare.value_keys.as_deref())
        else {
            return Err(());
        };
        map.next_after(norm)
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn was_used_as_prototype(&self) -> bool {
        self.extras()
            .is_some_and(|extras| extras.prototype_lookup != PrototypeLookupState::Ordinary)
    }

    #[quench_macros::test_visible]
    pub(crate) fn mark_as_prototype(&mut self) {
        if !self.was_used_as_prototype() {
            // A prototype's elements answer its dependents' reads: no proof replaces them.
            super::array_proofs::retire_array_storage_proofs();
            self.note_global_layout_change();
            self.extras_mut().prototype_lookup = PrototypeLookupState::Setup;
            self.mark_element_fact(ElementFacts::PROTOTYPE | ElementFacts::OBSERVED_VALUES);
        }
    }

    pub(crate) fn prototype_lookup_ready(&self) -> bool {
        self.extras()
            .is_some_and(|extras| extras.prototype_lookup == PrototypeLookupState::Ready)
    }

    pub(crate) fn prepare_prototype_lookup(&mut self) {
        if self.was_used_as_prototype() {
            self.extras_mut().prototype_lookup = PrototypeLookupState::Ready;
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
        self.set_aux(self.aux() | crate::value_vec::CONSTANT_FORM);
    }

    /// A write to one of this object's values, or a change of its layout or storage: where
    /// code holds its values (`holds_constant_mark`), that code retires, by the object's exact
    /// shape as it subscribed (`watch_prototype_values`), and the mark clears, so later stores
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
        self.set_aux(self.aux() & !crate::value_vec::CONSTANT_FORM);
    }
    #[inline(always)]
    pub(crate) fn set_shape(&mut self, shape: u32, arena: &mut ValueArena) {
        self.note_constant_write();
        arena.note_shape_transition(self.shape(), shape);
        if self.was_used_as_prototype() {
            arena.note_prototype_shape_mutation();
        }
        self.note_prototype_layout_change();
        self.note_global_layout_change();
        self.renumber_shape(shape);
    }
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn is_extensible(&self) -> bool {
        self.properties().is_extensible()
    }
    /// Whether a cached add transition (`FieldAddCache`) applies to this object as to the
    /// ordinary object that recorded it: it is extensible, and no arguments object or module
    /// namespace, whose exotic own properties its shape does not describe.
    #[inline(always)]
    pub(crate) fn admits_cached_add(&self) -> bool {
        self.is_extensible() && !self.has_exotic_access()
    }
    /// Whether the object's property access is not the ordinary one its shape describes: an
    /// arguments object, a module namespace or a proxy's own object. A header bit, so fast
    /// paths need not read the extras (`ObjectBrand`).
    #[inline(always)]
    pub(crate) fn has_exotic_access(&self) -> bool {
        self.aux() & crate::value_vec::EXOTIC_ACCESS != 0
    }
    #[inline(always)]
    pub(super) fn brand(&self) -> ObjectBrand {
        self.extras()
            .and_then(ObjectExtras::rare)
            .map_or(ObjectBrand::Ordinary, |rare| rare.brand)
    }
    #[inline(always)]
    pub(super) fn element_facts(&self) -> ElementFacts {
        self.extras()
            .map_or(ElementFacts(0), |extras| ElementFacts(extras.element_facts))
    }
    pub(super) fn mark_element_fact(&mut self, bit: u8) {
        self.extras_mut().element_facts |= bit;
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_extensible(&mut self, value: bool) {
        let mut properties = ValueVec::from_parts(self.meta() & VALUE_VEC_INTEGRITY_BITS, 0);
        properties.set_extensible(value);
        self.set_meta((self.meta() & !VALUE_VEC_INTEGRITY_BITS) | properties.into_parts().0);
    }
    #[inline]
    pub(crate) fn is_frozen(&self) -> bool {
        self.properties().is_frozen()
    }
    pub(crate) fn set_frozen(&mut self, value: bool) {
        self.note_prototype_layout_change();
        self.note_global_layout_change();
        super::array_proofs::retire_array_storage_proofs();
        let mut properties = ValueVec::from_parts(self.meta() & VALUE_VEC_INTEGRITY_BITS, 0);
        properties.set_frozen(value);
        self.set_meta((self.meta() & !VALUE_VEC_INTEGRITY_BITS) | properties.into_parts().0);
    }
    #[inline]
    pub(crate) fn arguments_map(&self) -> Option<&BitSet> {
        self.extras()?.rare()?.arguments_map.as_ref()
    }
    pub(crate) fn arguments_map_mut(&mut self) -> Option<&mut BitSet> {
        self.extras_mut_existing()?
            .rare_mut_existing()?
            .arguments_map
            .as_mut()
    }
    pub(crate) fn window_depth(&self) -> Option<usize> {
        self.extras()?
            .rare()?
            .window_depth
            .map(|depth| depth as usize)
    }
    pub fn set_window_depth(&mut self, depth: usize) {
        if let Some(rare) = self
            .extras_mut_existing()
            .and_then(ObjectExtras::rare_mut_existing)
        {
            rare.window_depth = u32::try_from(depth).ok();
        }
    }
    /// The parameter argument `index` aliases, which is `index` itself while it stays mapped.
    pub(crate) fn mapped_argument_slot(&self, index: usize) -> Option<usize> {
        self.arguments_map()?.contains(index).then_some(index)
    }
    /// Maps the first `count` arguments to the parameters of the same index.
    pub(crate) fn set_arguments_map(&mut self, count: usize) {
        super::array_proofs::retire_array_storage_proofs();
        self.extras_mut().rare_mut().arguments_map = Some(BitSet::from_fn(count, |_| true));
    }
    pub(crate) fn set_arguments_object(&mut self) {
        self.extras_mut().rare_mut().brand = ObjectBrand::Arguments;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }
    /// Whether the object's elements are ordinary and all dense, as `dense_array_length`
    /// needs them: it is extensible and not frozen, and holds no indexed or `length`
    /// descriptor, no arguments mapping and never held sparse elements
    /// (`mark_sparse_elements`, which every sparse write makes). Read from the header bits
    /// and one mask of the extras' element facts.
    #[inline(always)]
    pub(crate) fn holds_ordinary_elements(&self) -> bool {
        self.meta() & VALUE_VEC_INTEGRITY_BITS == 0
            && !self.has_exotic_access()
            && !self.element_facts().has(ElementFacts::NOT_ORDINARY)
    }
    #[inline]
    pub fn is_arguments_object(&self) -> bool {
        self.brand() == ObjectBrand::Arguments
    }
    #[inline]
    pub(crate) fn has_indexed_descriptors(&self) -> bool {
        self.element_facts().has(ElementFacts::INDEXED_DESCRIPTORS)
    }
    pub(crate) fn mark_indexed_descriptors(&mut self) {
        self.note_prototype_layout_change();
        super::array_proofs::retire_array_storage_proofs();
        self.mark_element_fact(ElementFacts::INDEXED_DESCRIPTORS);
    }
    /// Whether the object ever held sparse elements (`mark_sparse_elements`).
    #[inline(always)]
    pub(crate) fn has_sparse_elements(&self) -> bool {
        self.element_facts().has(ElementFacts::SPARSE_ELEMENTS)
    }
    pub(crate) fn mark_sparse_elements(&mut self) {
        self.mark_element_fact(ElementFacts::SPARSE_ELEMENTS);
    }
    pub(crate) fn has_length_descriptor(&self) -> bool {
        self.element_facts().has(ElementFacts::LENGTH_DESCRIPTOR)
    }
    pub(crate) fn mark_length_descriptor(&mut self) {
        self.mark_element_fact(ElementFacts::LENGTH_DESCRIPTOR);
    }
    /// Whether the VM's descriptor table may hold an entry for this object: lookups of an
    /// object without one need not probe the table.
    #[inline(always)]
    pub(crate) fn has_side_descriptors(&self) -> bool {
        self.element_facts().has(ElementFacts::SIDE_DESCRIPTORS)
    }
    /// A prototype's side descriptors can name keys its shape lacks, which retires the
    /// proofs (its subject's, `ChainCell`) that found them absent.
    pub(crate) fn mark_side_descriptors(&mut self) {
        self.note_prototype_layout_change();
        self.mark_element_fact(ElementFacts::SIDE_DESCRIPTORS);
    }
    pub(crate) fn is_raw_json(&self) -> bool {
        self.brand() == ObjectBrand::RawJson
    }
    pub(crate) fn set_raw_json(&mut self) {
        self.extras_mut().rare_mut().brand = ObjectBrand::RawJson;
    }

    pub(crate) fn external_address(&self) -> Option<usize> {
        self.extras()?.rare()?.external_address
    }
    pub(crate) fn set_external_address(&mut self, address: usize) {
        let extras = self.extras_mut().rare_mut();
        extras.external_address = Some(address);
        extras.structured_serialization = StructuredSerialization::Forbidden;
    }

    /// A namespace is exotic (`set_module_namespace`), so the flag in the object's own word
    /// rules out every other object without reading its extras.
    #[inline(always)]
    pub fn is_module_namespace(&self) -> bool {
        self.has_exotic_access() && self.brand() == ObjectBrand::ModuleNamespace
    }
    /// A proxy's own object: the handler answers every access, so no shape a cache records
    /// may match it.
    pub(crate) fn proxy(proto: Value) -> Self {
        let mut object = Self::new(proto);
        object.set_aux(object.aux() | crate::value_vec::EXOTIC_ACCESS);
        object
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_namespace(&mut self) {
        self.extras_mut().rare_mut().brand = ObjectBrand::ModuleNamespace;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }
    pub(crate) fn module_bindings(&self) -> &[(Atom, ProgramId, u16)] {
        self.extras()
            .and_then(ObjectExtras::rare)
            .map_or(&[], |rare| &rare.module_bindings)
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_bindings(&mut self, bindings: Vec<(Atom, ProgramId, u16)>) {
        self.extras_mut().rare_mut().module_bindings = bindings;
    }
    #[inline]
    pub(crate) fn deferred_module(&self) -> Option<&crate::ModuleSource> {
        self.extras()?.rare()?.deferred_module.as_ref()
    }
    pub(crate) fn set_deferred_module(&mut self, module: Option<crate::ModuleSource>) {
        self.extras_mut().rare_mut().deferred_module = module;
    }
    pub(crate) fn allocated_extra_bytes(&self) -> usize {
        self.extras().map_or(0, ObjectExtras::allocated_bytes)
    }

    pub(crate) fn module_binding(&self, atom: Atom) -> Option<(ProgramId, u16)> {
        self.module_bindings()
            .iter()
            .find_map(|(name, program, slot)| (*name == atom).then_some((*program, *slot)))
    }
}
