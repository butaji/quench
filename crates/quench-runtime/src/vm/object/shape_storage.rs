//! Shape growth, dictionary marks, property attributes, descriptors and index-free chain proofs.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;

impl Vm {
    pub(in crate::vm) fn append_shape(
        &mut self,
        parent: ShapeId,
        transition: ShapeTransition,
        storage_len: usize,
    ) -> ShapeId {
        let child = self.grown_shape(parent, transition, storage_len);
        let next = self.shape.transitions.append(&mut self.shapes, child);
        let parent_length = self.shapes[parent.index()].storage_len();
        self.heap
            .register_property_shape(next, storage_len, Some((parent, parent_length)));
        next
    }

    /// The child of `parent` by `transition`, holding `storage_len` values: the parent's
    /// dictionary trigger, facts and long walks carried over, and its lookup index extended by
    /// the transition.
    fn grown_shape(
        &mut self,
        parent: ShapeId,
        transition: ShapeTransition,
        storage_len: usize,
    ) -> Shape {
        let dictionary_trigger = match transition {
            ShapeTransition::Dictionary { trigger } => Some(trigger),
            _ => self.shapes[parent.index()].dictionary_trigger(),
        };
        let parent_facts = self.shapes[parent.index()].facts;
        // The object that grew has moved to the child, so the parent's lookup index moves
        // with it, extended by the transition, and so do the long walks it has spent toward
        // one; an object left on the parent rebuilds it after `SHAPE_INDEX_LONG_WALKS` long
        // walks. Otherwise every intermediate shape of a growing wide object (the global
        // object during bootstrap) kept a full index, or each one walked its whole chain anew.
        let long_walks = self.shapes[parent.index()].long_walks();
        let lookup_index = self.shapes[parent.index()]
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
    /// `length` values (the new length): the size the shape tree predicts. It follows the only shared
    /// child of each shape while that child is an `Add` of one more slot, and takes the length
    /// the chain reaches, clamped to `length..=PREDICTED_RUN_CAP_FACTOR * length`, as a size
    /// class. Walked only on a move, which already copies the run, never on an add that stays.
    pub(in crate::vm) fn predicted_run_capacity(&self, shape: ShapeId, length: usize) -> usize {
        let cap = length * crate::value_vec::PREDICTED_RUN_CAP_FACTOR;
        let mut extent = length;
        let mut cursor = shape;
        while extent < cap {
            let entry = &self.shapes[cursor.index()];
            if entry.facts.children() != 1 || entry.is_dictionary() {
                break;
            }
            let child_id = ShapeId::from_raw(entry.last_child.get());
            let Some(child) = self.shapes.get(child_id.index()) else {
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
    pub(in crate::vm) fn shape_appends_one_slot(&self, from: ShapeId, to: ShapeId) -> bool {
        let (Some(from_shape), Some(to_shape)) =
            (self.shapes.get(from.index()), self.shapes.get(to.index()))
        else {
            return false;
        };
        to_shape.parent() == Some(from)
            && to_shape.storage_len == from_shape.storage_len + 1
            && !self.shape_is_dictionary(from)
            && !self.shape_is_dictionary(to)
    }

    #[inline]
    pub fn shape_is_dictionary(&self, shape: ShapeId) -> bool {
        self.shapes[shape.index()].is_dictionary()
    }
    /// Whether a property of `shape` may be an accessor: a dictionary shape keeps its
    /// attributes outside its transitions, any other knows from its chain (`ShapeFacts`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn shape_may_have_accessors(&self, shape: ShapeId) -> bool {
        let entry = &self.shapes[shape.index()];
        entry.is_dictionary() || entry.facts.accessors()
    }
    /// Whether a property of `shape` may be an accessor with a setter (`ShapeFacts::ACCESSOR_PAIRS`):
    /// a dictionary shape keeps its attributes outside its transitions, any other knows from
    /// its chain.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn shape_may_have_accessor_pairs(&self, shape: ShapeId) -> bool {
        let entry = &self.shapes[shape.index()];
        entry.is_dictionary() || entry.facts.accessor_pairs()
    }
    /// Whether a property of `shape` may be keyed by a symbol or private name (`ShapeFacts::HAS_SYMBOL_KEY`):
    /// a dictionary shape keeps its keys outside its transitions, any other knows from its chain.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn shape_may_have_symbol_keys(&self, shape: ShapeId) -> bool {
        let entry = &self.shapes[shape.index()];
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
        let storage_len = self.shapes[shape.index()].storage_len();
        let dictionary_shape =
            self.append_shape(shape, ShapeTransition::Dictionary { trigger }, storage_len);
        self.heap.set_object_shape(object, dictionary_shape);
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn own_shape_slot(&self, object: Value, atom: Atom) -> Option<SlotIndex> {
        self.object_data(object)
            .and_then(|data| self.shape_slot(data.shape(), atom))
    }

    /// `property_attributes` of `key` on `object` given its shape `slot` (`own_shape_slot`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn property_attributes_at(
        &self,
        object: Value,
        key: PropertyKey,
        slot: Option<SlotIndex>,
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
                (key == PropertyKey::string(self.atom.length)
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn side_descriptor(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<PropertyAttributes> {
        if self
            .object_data(object)
            .is_some_and(|data| !data.has_side_descriptors(&self.heap.extras_arena))
        {
            return None;
        }
        self.descriptors.get(&(object, key)).copied()
    }
    /// The one place descriptors are recorded. Objects remember whether any index-keyed entry
    /// exists, so they can skip the per-index descriptor proof, and whether a `length` one does,
    /// so arrays can skip the lookup of their length's attributes.
    pub(in crate::vm) fn insert_descriptor(
        &mut self,
        object: Value,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) {
        let (length, index) = match key {
            PropertyKey::String(atom) => (
                atom == self.atom.length,
                self.is_array_index_atom(atom),
            ),
            _ => (false, false),
        };
        if let Some(mut edge) = self.heap.object_mutation(object) {
            edge.mark_descriptors(index, length);
        }
        self.descriptors.insert((object, key), attributes);
    }

    /// `lacks_own_index` of a holder whose object `data` the caller has read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn object_lacks_own_index(
        &self,
        holder: Value,
        data: &Object,
        index: usize,
    ) -> bool {
        !data.has_indexed_descriptors(&self.heap.extras_arena)
            && !self.own_element_present(holder, index)
            && (self.heap.object_boxed_primitive(holder).is_none()
                || self
                    .string_wrapper_length(holder)
                    .is_none_or(|length| index >= length))
    }

    /// Whether no prototype on the chain from `first` holds an array index: answered by the
    /// held proof for its link (`ProofKind::IndexFreeChain`), which a change to any prototype it read retires.
    #[inline]
    pub(in crate::vm) fn chain_holds_no_index(&self, first: Value) -> bool {
        self.heap
            .dependencies()
            .index_free_chain_holds(crate::heap::ProtoLink::of(first))
            || self.prove_index_free_chain(first)
    }

    /// `chain_holds_no_index` past its proof: the walk, recording the proof on each
    /// prototype it read when it holds and every one is watched (`Heap::mark_prototype`),
    /// so a change to any of them retires it.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn prove_index_free_chain(&self, first: Value) -> bool {
        let mut subjects = Vec::new();
        let mut current = first;
        while !current.is_null() {
            let Some(data) = self.object_data(current) else {
                return false;
            };
            if self.holder_may_hold_index(current, data) {
                return false;
            }
            subjects.push(data.watched_subject(&self.heap.extras_arena));
            current = data.proto();
        }
        if let Some(subjects) = subjects.into_iter().collect::<Option<Vec<u32>>>() {
            self.record_index_free_proof(first, &subjects);
        }
        true
    }
}
