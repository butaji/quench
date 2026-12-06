//! Index-freedom proofs for prototype chains: whether an object or its prototypes can hold an element at a given index, and the cached proofs recorded for them.

use super::*;

impl Vm {
    /// The attributes of `holder`'s own property at array index `index`, named by `atom` when
    /// one exists (an index no atom names keys no named property): an element of an array or
    /// arguments object, or a named property such as a String wrapper's character. A frozen
    /// holder's elements are read-only.
    pub(in crate::vm) fn own_index_attributes(
        &self,
        holder: Value,
        index: usize,
        atom: Option<Atom>,
    ) -> Option<PropertyAttributes> {
        if self.lacks_own_index(holder, index) {
            return None;
        }
        let named =
            atom.and_then(|atom| self.property_attributes(holder, PropertyKey::string(atom)));
        if self.own_element_present(holder, index) {
            let attributes = named.unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
            let frozen = self.object_data(holder).is_some_and(Object::is_frozen);
            return Some(PropertyAttributes {
                writable: attributes.writable && !frozen,
                ..attributes
            });
        }
        let held = self
            .string_wrapper_length(holder)
            .is_some_and(|length| index < length)
            || atom.is_some_and(|atom| self.own_property(holder, atom).is_some());
        named.filter(|attributes| held || attributes.accessor)
    }

    /// Whether `holder` provably has no own property at array index `index` without naming
    /// it: no element there, no index-keyed descriptor and no index name among its shape's
    /// keys.
    pub(super) fn lacks_own_index(&self, holder: Value, index: usize) -> bool {
        self.object_data(holder)
            .is_some_and(|data| self.object_lacks_own_index(holder, data, index))
    }

    /// Whether any key of `shape` is an array-index name, memoized on the immutable shape
    /// from its nearest known ancestor. A dictionary shape answers conservatively.
    pub(in crate::vm) fn shape_has_index_key(&self, shape: u32) -> bool {
        if self.shape_is_dictionary(shape) {
            return true;
        }
        if let Some(known) = self.shape_state.shapes[shape as usize].index_keys() {
            return known;
        }
        let mut current = Some(shape);
        let found = loop {
            let Some(id) = current else {
                break false;
            };
            let candidate = &self.shape_state.shapes[id as usize];
            if let Some(known) = candidate.index_keys() {
                break known;
            }
            if let ShapeTransition::Add {
                key: PropertyKey::String(atom),
                ..
            } = candidate.transition
                && self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            {
                break true;
            }
            current = candidate.parent();
        };
        self.shape_state.shapes[shape as usize].set_index_keys(found);
        found
    }

    /// Whether array `array` has no element, dense or sparse.
    pub(super) fn array_holds_no_element(&self, array: Value) -> bool {
        self.core
            .heap
            .array_elements(array)
            .is_none_or(|elements| elements.is_empty())
            && self.core.heap.sparse_length(array).is_none()
    }

    /// Records the proof that the chain from `first` holds no index name, over its watched `subjects`.
    pub(super) fn record_index_free_proof(&self, first: Value, subjects: &[u32]) {
        let next = self
            .object_data(first)
            .map_or(Value::NULL, |data| data.proto());
        let proof = crate::heap::IndexFreeChainProof::new(first, next);
        // The link word mirrors the held proof only where that proof covers `Array.prototype`'s
        // chain. Recording any other proof replaces a held one, so the word clears then.
        let link = if first == self.array_prototype_for_realm(self.core.realm.globals) {
            u64::from(proof.links[0])
        } else {
            crate::heap::NO_INDEX_FREE_CHAIN_LINK
        };
        self.core.heap.dependencies().prove(
            crate::heap::ProofKind::IndexFreeChain,
            subjects,
            |proofs| {
                proofs.index_free_chain = Some(proof);
                crate::heap::set_index_free_chain_link(link);
            },
        );
    }

    /// Whether `object` (its `data`) may answer an index key itself: indexed descriptors, an
    /// exotic or boxed-primitive object, an index key in its shape, or no ordinary object.
    pub(super) fn may_hold_index(&self, object: Value, data: &Object, is_array: bool) -> bool {
        data.has_indexed_descriptors()
            || data.is_arguments_object()
            || data.boxed_primitive().is_some()
            || data.is_module_namespace()
            || data.deferred_module().is_some()
            || self.shape_has_index_key(data.shape())
            || (!is_array && self.core.heap.ordinary_object(object).is_none())
    }

    /// Whether OrdinarySet of array index `index` on `object`, which holds no own property
    /// there, ends in a plain data definition on `object`: no prototype answers it with an
    /// accessor, read-only data or an exotic [[Set]] (proxy, typed array, module namespace).
    pub(in crate::vm) fn inherited_index_unclaimed(&self, object: Value, index: usize) -> bool {
        let first = self.object_data(object).map(|data| data.proto());
        if first.is_some_and(|first| self.chain_holds_no_index(first)) {
            return true;
        }
        let mut atom = None;
        let mut current = first;
        while let Some(holder) = current.filter(|value| !value.is_null()) {
            // A direct object or array record is neither a Proxy nor a typed array, whose
            // cells only a slot holds.
            let record =
                holder.direct_object_index().is_some() || holder.direct_array_index().is_some();
            if !record
                && matches!(
                    self.core.heap.get(holder),
                    Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
                )
            {
                return false;
            }
            let Some(data) = self.object_data(holder) else {
                return false;
            };
            if data.is_module_namespace() {
                return false;
            }
            if !self.object_lacks_own_index(holder, data, index) {
                let atom = *atom.get_or_insert_with(|| self.lookup_array_index_atom(index));
                if let Some(attributes) = self.own_index_attributes(holder, index, atom) {
                    return !attributes.accessor && attributes.writable;
                }
            }
            current = Some(data.proto());
        }
        true
    }

    /// Whether no prototype of `object` holds array index `index` or could answer it outside
    /// its storage (a proxy, typed array, module namespace, arguments object or boxed
    /// primitive): HasProperty of the index, where `object` holds none, is then false.
    pub(in crate::vm) fn inherited_index_absent(&self, object: Value, index: usize) -> bool {
        let mut current = self.object_data(object).map(|data| data.proto());
        while let Some(holder) = current.filter(|value| !value.is_null()) {
            if matches!(
                self.core.heap.get(holder),
                Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
            ) {
                return false;
            }
            let Some(data) = self.object_data(holder) else {
                return false;
            };
            if data.has_exotic_access()
                || data.boxed_primitive().is_some()
                || !self.lacks_own_index(holder, index)
            {
                return false;
            }
            current = Some(data.proto());
        }
        true
    }

    /// Whether storing each index of `indices`, none of them own, on `array` is a plain
    /// data definition (`inherited_index_unclaimed`). A single index (a push) is checked
    /// alone, which costs less than the chain-wide proof; a wider range proves the chain once.
    pub(in crate::vm) fn array_indices_store_plainly(
        &self,
        array: Value,
        mut indices: std::ops::Range<usize>,
    ) -> bool {
        if indices.len() > 1 && self.prototypes_hold_no_index(array) {
            return true;
        }
        indices.all(|index| self.inherited_index_unclaimed(array, index))
    }

    /// Whether no prototype of `object` holds any array index or could answer one outside its
    /// storage: OrdinarySet of an index `object` lacks then defines it on `object`
    /// (`inherited_index_unclaimed`), and HasProperty of it finds nothing inherited
    /// (`inherited_index_absent`), whichever the index.
    pub fn prototypes_hold_no_index(&self, object: Value) -> bool {
        let first = self.object_data(object).map(|data| data.proto());
        self.chain_from_holds_no_index(first)
    }

    /// `prototypes_hold_no_index` of the chain that starts at `first`, the prototype of the object
    /// being checked; `None` where that object has no record.
    pub(in crate::vm) fn chain_from_holds_no_index(&self, first: Option<Value>) -> bool {
        // The held proof answers a chain it covers without the walk.
        if first.is_some_and(|first| self.chain_holds_no_index(first)) {
            return true;
        }
        let mut current = first;
        while let Some(holder) = current.filter(|value| !value.is_null()) {
            // A direct object or array record is neither a Proxy nor a typed array, whose
            // cells only a slot holds.
            let record =
                holder.direct_object_index().is_some() || holder.direct_array_index().is_some();
            if !record
                && matches!(
                    self.core.heap.get(holder),
                    Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
                )
            {
                return false;
            }
            let Some(data) = self.object_data(holder) else {
                return false;
            };
            if self.holder_may_hold_index(holder, data) {
                return false;
            }
            current = Some(data.proto());
        }
        true
    }

    /// Whether a prototype `holder` (its object `data`) may hold an index name, which the walk of
    /// `chain_from_holds_no_index` cannot prove absent: exotic or indexed state, a shape with an
    /// index key, a sparse length, or a live element.
    pub(super) fn holder_may_hold_index(&self, holder: Value, data: &Object) -> bool {
        data.has_exotic_access()
            || data.boxed_primitive().is_some()
            || data.has_indexed_descriptors()
            || self.shape_has_index_key(data.shape())
            || self.core.heap.sparse_length(holder).is_some()
            || self
                .heap
                .array(holder)
                .is_some_and(|array| array.elements().iter().any(|value| !value.is_deleted()))
    }
}
