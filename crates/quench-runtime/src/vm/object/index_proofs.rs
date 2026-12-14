//! Index-freedom proofs for prototype chains: whether an object or its prototypes can hold an element at a given index, and the cached proofs recorded for them.

use super::*;

impl Vm {
    /// The attributes of `holder`'s own property at array index `index`, named by `atom` when
    /// one exists: an element of its indexed store, or a named property such as a String
    /// wrapper's character. A frozen holder's elements are read-only.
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
            let frozen = self.object_data(holder).is_some_and(|object| object.is_frozen(self.heap.extras_arena()));
            return Some(PropertyAttributes {
                writable: attributes.writable && !frozen,
                ..attributes
            });
        }
        let held = self
            .string_wrapper_length(holder)
            .is_some_and(|length| index < length);
        named.filter(|attributes| held || attributes.accessor)
    }

    /// Whether `holder` provably has no own property at array index `index`: no element there
    /// and no index-keyed descriptor.
    pub(super) fn lacks_own_index(&self, holder: Value, index: usize) -> bool {
        self.object_data(holder)
            .is_some_and(|data| self.object_lacks_own_index(holder, data, index))
    }

    /// Records the proof that the chain from `first` holds no index name, over its watched `subjects`.
    pub(super) fn record_index_free_proof(&self, first: Value, subjects: &[u32]) {
        let next = self
            .object_data(first)
            .map_or(Value::NULL, |data| data.proto());
        let proof = crate::heap::IndexFreeChainProof::new(first, next);
        // The link word mirrors the held proof only where that proof covers `Array.prototype`'s
        // chain. Recording any other proof replaces a held one, so the word clears then.
        let link = if first == self.array_prototype_for_realm(self.realm.globals) {
            u64::from(proof.links[0])
        } else {
            crate::heap::NO_INDEX_FREE_CHAIN_LINK
        };
        self.heap.dependencies().prove(
            crate::heap::ProofKind::IndexFreeChain,
            subjects,
            |proofs| {
                proofs.index_free_chain = Some(proof);
                crate::heap::set_index_free_chain_link(link);
            },
        );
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
                    self.heap.get(holder),
                    Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
                )
            {
                return false;
            }
            let Some(data) = self.object_data(holder) else {
                return false;
            };
            if data.is_module_namespace(self.heap.extras_arena()) {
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
                self.heap.get(holder),
                Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
            ) {
                return false;
            }
            let Some(data) = self.object_data(holder) else {
                return false;
            };
            if data.has_exotic_access()
                || self.heap.object_boxed_primitive(holder).is_some()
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
                    self.heap.get(holder),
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

    /// Whether an object `holder` (its object `data`) may hold an index the walk of
    /// `chain_from_holds_no_index` cannot prove absent: own state that decides an index
    /// (`own_state_decides_index`), a sparse part, or a live dense element.
    pub(super) fn holder_may_hold_index(&self, holder: Value, data: &Object) -> bool {
        let is_array = data.is_array();
        self.own_state_decides_index(holder, data)
            || self.heap.sparse_length(holder).is_some()
            || (0..data.element_len_where(is_array, self.heap.extras_arena(), self.heap.element_arena())).any(|slot| {
                data.element_at_where(is_array, slot, self.heap.extras_arena(), self.heap.element_arena())
                    .is_some_and(|value| !value.is_deleted())
            })
    }
}
