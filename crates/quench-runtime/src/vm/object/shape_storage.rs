//! Shape growth, dictionary marks, property attributes, descriptors and index-free chain proofs.

use super::*;

impl Vm {
    pub(in crate::vm) fn append_shape(
        &mut self,
        parent: u32,
        transition: ShapeTransition,
        storage_len: usize,
    ) -> u32 {
        #[cfg(feature = "profile-memory")]
        self.trace_shape_transition(&transition);
        let next =
            u32::try_from(self.shape_state.shapes.len()).expect("object shape table exhausted");
        let child = self.grown_shape(parent, transition, storage_len);
        push_child(&mut self.shape_state.shapes, child);
        let parent_length = self.shape_state.shapes[parent as usize].storage_len();
        self.core
            .heap
            .register_property_shape(next, storage_len, Some((parent, parent_length)));
        next
    }

    /// The child of `parent` by `transition`, holding `storage_len` values: the parent's
    /// dictionary trigger, facts and long walks carried over, and its lookup index extended by
    /// the transition.
    fn grown_shape(
        &mut self,
        parent: u32,
        transition: ShapeTransition,
        storage_len: usize,
    ) -> Shape {
        let dictionary_trigger = match transition {
            ShapeTransition::Dictionary { trigger } => Some(trigger),
            _ => self.shape_state.shapes[parent as usize].dictionary_trigger(),
        };
        let parent_facts = self.shape_state.shapes[parent as usize].facts;
        // The object that grew has moved to the child, so the parent's lookup index moves
        // with it, extended by the transition, and so do the long walks it has spent toward
        // one; an object left on the parent rebuilds it after `SHAPE_INDEX_LONG_WALKS` long
        // walks. Otherwise every intermediate shape of a growing wide object (the global
        // object during bootstrap) kept a full index, or each one walked its whole chain anew.
        let long_walks = self.shape_state.shapes[parent as usize].long_walks();
        let lookup_index = self.shape_state.shapes[parent as usize]
            .lookup_index
            .take()
            .and_then(|index| index.extended_by(transition));
        let mut child = Shape::child(
            Some(parent),
            transition,
            storage_len,
            dictionary_trigger,
            parent_facts,
        );
        child.set_long_walks(long_walks);
        if let Some(index) = lookup_index {
            child.lookup_index = OnceCell::from(index);
        }
        child
    }
    /// The capacity an add that moves an object's arena run to `shape` reserves for a run of
    /// `length` values (the new length): the size the shape tree predicts. It follows the only
    /// child of each shape while that child is an `Add` of one more slot, and takes the length
    /// the chain reaches, clamped to `length..=PREDICTED_RUN_CAP_FACTOR * length`, as a size
    /// class. Walked only on a move, which already copies the run, never on an add that stays.
    pub(in crate::vm) fn predicted_run_capacity(&self, shape: u32, length: usize) -> usize {
        let cap = length * crate::value_vec::PREDICTED_RUN_CAP_FACTOR;
        let mut extent = length;
        let mut cursor = shape;
        while extent < cap {
            let entry = &self.shape_state.shapes[cursor as usize];
            if entry.facts.children() != 1 || entry.is_dictionary() {
                break;
            }
            let child_id = entry.last_child.get();
            let Some(child) = self.shape_state.shapes.get(child_id as usize) else {
                break;
            };
            if child.parent() != Some(cursor)
                || !matches!(child.transition, ShapeTransition::Add { .. })
                || child.storage_len() != entry.storage_len() + 1
            {
                break;
            }
            extent = child.storage_len();
            cursor = child_id;
        }
        crate::value_vec::capacity_class(extent.clamp(length, cap))
    }

    /// Whether `to` is `from` extended by one appended property slot: the shape an add of
    /// one new data property makes, which `Heap::property_add` can apply directly.
    pub(in crate::vm) fn shape_appends_one_slot(&self, from: u32, to: u32) -> bool {
        let (Some(from_shape), Some(to_shape)) = (
            self.shape_state.shapes.get(from as usize),
            self.shape_state.shapes.get(to as usize),
        ) else {
            return false;
        };
        to_shape.parent == from
            && to_shape.storage_len == from_shape.storage_len + 1
            && !self.shape_is_dictionary(from)
            && !self.shape_is_dictionary(to)
    }

    pub fn shape_is_dictionary(&self, shape: u32) -> bool {
        self.shape_state.shapes[shape as usize].is_dictionary()
    }
    /// Whether a property of `shape` may be an accessor: a dictionary shape keeps its
    /// attributes outside its transitions, any other knows from its chain (`ShapeFacts`).
    #[inline(always)]
    pub fn shape_may_have_accessors(&self, shape: u32) -> bool {
        let entry = &self.shape_state.shapes[shape as usize];
        entry.is_dictionary() || entry.facts.accessors()
    }
    /// Whether a property of `shape` may be an accessor with a setter (`ShapeFacts::ACCESSOR_PAIRS`):
    /// a dictionary shape keeps its attributes outside its transitions, any other knows from
    /// its chain.
    #[inline(always)]
    pub(in crate::vm) fn shape_may_have_accessor_pairs(&self, shape: u32) -> bool {
        let entry = &self.shape_state.shapes[shape as usize];
        entry.is_dictionary() || entry.facts.accessor_pairs()
    }
    /// Whether a property of `shape` may be keyed by a symbol or private name (`ShapeFacts::HAS_SYMBOL_KEY`):
    /// a dictionary shape keeps its keys outside its transitions, any other knows from its chain.
    #[inline(always)]
    pub(in crate::vm) fn shape_may_have_symbol_keys(&self, shape: u32) -> bool {
        let entry = &self.shape_state.shapes[shape as usize];
        entry.facts.is_dictionary() || entry.facts.has_symbol_key()
    }
    #[quench_macros::test_visible]
    pub(in crate::vm) fn mark_object_dictionary(
        &mut self,
        object: Value,
        trigger: DictionaryTrigger,
    ) {
        let Some(shape) = self.object_data(object).map(Object::shape) else {
            return;
        };
        if self.shape_is_dictionary(shape) {
            return;
        }
        let storage_len = self.shape_state.shapes[shape as usize].storage_len();
        let dictionary_shape =
            self.append_shape(shape, ShapeTransition::Dictionary { trigger }, storage_len);
        self.core.heap.set_object_shape(object, dictionary_shape);
        self.core.profile.dictionary_transition(trigger);
    }
    #[inline(always)]
    pub fn property_attributes(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<PropertyAttributes> {
        let slot = self
            .object_data(object)
            .and_then(|data| self.property_shape_slot(data.shape(), key));
        self.property_attributes_at(object, key, slot)
    }

    /// `object`'s own shape slot for `atom`: the slot `property_attributes` and `own_property`
    /// both resolve from its shape. A caller that reads both resolves it once and passes it to
    /// `property_attributes_at` and `own_property_at`.
    #[inline(always)]
    pub(in crate::vm) fn own_shape_slot(&self, object: Value, atom: Atom) -> Option<usize> {
        self.object_data(object)
            .and_then(|data| self.shape_slot(data.shape(), atom))
    }

    /// `property_attributes` of `key` on `object` given its shape `slot` (`own_shape_slot`).
    #[inline(always)]
    pub(in crate::vm) fn property_attributes_at(
        &self,
        object: Value,
        key: PropertyKey,
        slot: Option<usize>,
    ) -> Option<PropertyAttributes> {
        if let Some(slot) = slot
            && let Some(attributes) = self
                .object_data(object)
                .and_then(|data| self.slot_attributes(data, slot))
        {
            return Some(attributes);
        }
        // Non-shape properties, including array length and indexed elements,
        // keep explicit attributes in descriptors. Array length always exists;
        // its unchanged attributes derive from the array exotic contract.
        self.side_descriptor(object, key)
            .or_else(|| {
                (key == PropertyKey::string(self.atom_state.length_atom)
                    && self.own_array_length(object).is_some())
                .then_some(super::super::object_array::ARRAY_LENGTH_ATTRIBUTES)
            })
            .or_else(|| {
                self.string_wrapper_index(object, key)
                    .map(|_| super::super::string_wrapper::STRING_INDEX_ATTRIBUTES)
            })
    }
    /// `object`'s attributes for `key` in the descriptor table, which an object only has
    /// entries in once marked (`Object::has_side_descriptors`); any other value is looked up.
    #[inline(always)]
    pub(in crate::vm) fn side_descriptor(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<PropertyAttributes> {
        if self
            .object_data(object)
            .is_some_and(|data| !data.has_side_descriptors())
        {
            return None;
        }
        self.object_tables.descriptors.get(&(object, key)).copied()
    }
    /// The one place descriptors are recorded. Objects remember whether any index-keyed entry
    /// exists, so plain arrays can skip the per-index descriptor proof, and whether a `length`
    /// one does, so they can skip the lookup of their length's attributes.
    pub(in crate::vm) fn insert_descriptor(
        &mut self,
        object: Value,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) {
        let (length, index) = match key {
            PropertyKey::String(atom) => (
                atom == self.atom_state.length_atom,
                self.atom_class(atom).contains(AtomClass::ARRAY_INDEX),
            ),
            _ => (false, false),
        };
        if let Some(data) = self.object_data_mut(object) {
            data.mark_side_descriptors();
            if index {
                data.mark_indexed_descriptors();
            }
            if length {
                data.mark_length_descriptor();
            }
        }
        self.object_tables
            .descriptors
            .insert((object, key), attributes);
    }

    /// `lacks_own_index` of a holder whose object `data` the caller has read.
    #[inline(always)]
    pub(super) fn object_lacks_own_index(
        &self,
        holder: Value,
        data: &Object,
        index: usize,
    ) -> bool {
        !data.has_indexed_descriptors()
            && !self.shape_has_index_key(data.shape())
            && !self.own_element_present(holder, index)
            && (data.boxed_primitive().is_none()
                || self
                    .string_wrapper_length(holder)
                    .is_none_or(|length| index >= length))
    }

    /// Whether no prototype on the chain from `first` holds an array index: answered by the
    /// held proof (`IndexFreeChainProof`), which a change to any prototype it read retires.
    #[inline]
    pub(in crate::vm) fn chain_holds_no_index(&self, first: Value) -> bool {
        self.core
            .heap
            .dependencies()
            .index_free_chain()
            .is_some_and(|proof| proof.first == first || proof.next == first)
            || self.prove_index_free_chain(first)
    }

    /// `chain_holds_no_index` past its proof: the walk, recording the proof on each
    /// prototype it read when it holds and every one is watched (`Heap::mark_prototype`),
    /// so a change to any of them retires it.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn prove_index_free_chain(&self, first: Value) -> bool {
        let mut subjects = Vec::new();
        let mut array_holder = false;
        let mut current = first;
        while !current.is_null() {
            let Some(data) = self.object_data(current) else {
                return false;
            };
            let is_array = self.core.heap.array(current).is_some();
            if self.may_hold_index(current, data, is_array) {
                return false;
            }
            if is_array {
                // One array holder is proved empty; a chain of more is not proved.
                if array_holder || !self.array_holds_no_element(current) {
                    return false;
                }
                array_holder = true;
            }
            subjects.push(data.watched_subject());
            current = data.proto();
        }
        if let Some(subjects) = subjects.into_iter().collect::<Option<Vec<u32>>>() {
            self.record_index_free_proof(first, &subjects);
        }
        true
    }
}
