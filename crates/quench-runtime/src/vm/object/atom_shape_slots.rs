//! Atom class facts, shape slot lookups and slot attributes.

use super::*;

impl Vm {
    /// An index is always classified at registration. Asking only about
    /// indices never forces a numeric parse of an unrelated name.
    #[inline(always)]
    pub(in crate::vm) fn is_array_index_atom(&self, atom: Atom) -> bool {
        self.atom.classes[atom as usize]
            .get()
            .is_some_and(|class| class.contains(AtomClass::ARRAY_INDEX))
    }

    /// Name-derived property classes, computed from the atom text once per atom.
    #[inline(always)]
    pub fn atom_class(&self, atom: Atom) -> AtomClass {
        self.atom.classes[atom as usize]
            .get()
            .unwrap_or_else(|| self.derive_atom_class(atom))
    }

    #[cold]
    #[inline(never)]
    fn derive_atom_class(&self, atom: Atom) -> AtomClass {
        let name = self.atom_name(atom);
        let mut bits = 0;
        if name.starts_with(PRIVATE_NAME_PREFIX) {
            bits |= AtomClass::PRIVATE;
        }
        if !matches!(
            Self::typed_array_index_key(name),
            super::super::object_descriptors::TypedArrayIndexKey::NotCanonical
        ) {
            bits |= AtomClass::TYPED_ARRAY_INDEX;
        }
        if matches!(name, "caller" | "arguments") {
            bits |= AtomClass::RESTRICTED_FUNCTION_PROPERTY;
        }
        if matches!(
            name,
            "length" | "size" | "byteLength" | "byteOffset" | "buffer"
        ) {
            bits |= AtomClass::VIRTUAL_FIELD;
        }
        if name.starts_with('\0') {
            bits |= AtomClass::INTERNAL;
        }
        if name.contains(crate::bytecode::SELF_BINDING_MARKER) {
            bits |= AtomClass::SELF_BINDING;
        }
        let class = AtomClass::from_bits(bits);
        self.atom.classes[atom as usize].set(Some(class));
        class
    }

    #[inline(always)]
    pub fn is_private_name(&self, atom: Atom) -> bool {
        self.atom_class(atom).contains(AtomClass::PRIVATE)
    }

    #[inline(always)]
    pub fn shape_slot(&self, shape: u32, atom: Atom) -> Option<usize> {
        self.property_shape_slot(shape, PropertyKey::string(atom))
    }
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn property_shape_slot(&self, shape: u32, key: PropertyKey) -> Option<usize> {
        // A shape's lookup index, once it has one, is the home of its key -> slot facts; the
        // memo stands in only for index-less shapes, so a wide object's keys never evict them.
        let entry = &self.shapes[shape as usize];
        if let Some(index) = entry.lookup_index.get() {
            return index.slot(key).map(|slot| slot as usize);
        }
        if entry.is_dictionary() {
            return self
                .shape_lookup_index(shape)
                .slot(key)
                .map(|slot| slot as usize);
        }
        if self.shape.transitions.excludes_chain_key(key) {
            return None;
        }
        if let Some(slot) = self.shape.slot_memo.get(shape, key) {
            return slot.map(|slot| slot as usize);
        }
        let slot = self.walked_property_shape_slot(shape, key);
        // A slot past u32 is never memoized; it is walked again.
        if let Ok(recorded) = slot.map(u32::try_from).transpose() {
            self.shape.slot_memo.record(shape, key, recorded);
        }
        slot
    }
    /// `property_shape_slot` of a non-dictionary shape, from its lookup index or its chain.
    pub(super) fn walked_property_shape_slot(&self, shape: u32, key: PropertyKey) -> Option<usize> {
        if let Some(index) = self.shapes[shape as usize].lookup_index.get() {
            return index.slot(key).map(|slot| slot as usize);
        }
        // A key is only ever added to a shape that lacks it (`transition_data_property_shape`),
        // so a recorded add of `key` proves its absence without the walk. Objects that build
        // the same wide layout one key at a time (`__importStar`, decoded records) ask exactly
        // this on every intermediate shape; walking would also earn each of those shapes a
        // lookup index the size of its chain.
        if self.shapes[shape as usize].storage_len() >= SHAPE_INDEX_WALK_DISTANCE
            && self
                .shape
                .transitions
                .get(
                    &self.shapes,
                    shape,
                    ShapeTransitionKey::Add(key, DEFAULT_DATA_ATTRIBUTES),
                )
                .is_some()
        {
            return None;
        }
        let (slot, distance) = self.walk_shape_chain_for_key(shape, key);
        if distance >= SHAPE_INDEX_WALK_DISTANCE {
            self.note_long_shape_walk(shape);
        }
        slot
    }

    /// Walks the transitions from `shape` back to the one that added or deleted `key`: the slot it
    /// added (`None` for a delete, or no transition for the key), and how many transitions the walk
    /// passed.
    fn walk_shape_chain_for_key(&self, shape: u32, key: PropertyKey) -> (Option<usize>, usize) {
        let mut current = Some(shape);
        let mut distance = 0;
        let slot = loop {
            let Some(id) = current else {
                break None;
            };
            let shape = &self.shapes[id as usize];
            match shape.transition {
                ShapeTransition::Add {
                    key: candidate,
                    slot,
                    ..
                } if candidate == key => break Some(slot as usize),
                ShapeTransition::Delete { key: candidate, .. } if candidate == key => break None,
                ShapeTransition::FunctionName { .. }
                | ShapeTransition::FunctionNameReconfigured
                | ShapeTransition::FunctionLengthReconfigured
                | ShapeTransition::Constructed { .. }
                | ShapeTransition::Root
                | ShapeTransition::Add { .. }
                | ShapeTransition::Delete { .. }
                | ShapeTransition::Vacant
                | ShapeTransition::Descriptor { .. }
                | ShapeTransition::Dictionary { .. } => current = shape.parent(),
            }
            distance += 1;
        };
        (slot, distance)
    }
    /// A shape whose lookups repeatedly walk long transition chains (such as
    /// the global object or a builtin prototype) gets its lookup index. The
    /// index is linear in the chain length and is built only after
    /// `SHAPE_INDEX_LONG_WALKS` walks of at least that order already ran, so
    /// index memory stays proportional to walking work already spent.
    #[cold] // AUDIT(TOD-2538 #68) open work order (do it, then delete this comment; never delete it unfixed): delete this walk heuristic; slot indexes are built at shape creation, so no walk is counted or indexed here.
    pub(in crate::vm) fn note_long_shape_walk(&self, shape: u32) {
        let entry = &self.shapes[shape as usize];
        let walks = entry.long_walks() + 1;
        if walks < SHAPE_INDEX_LONG_WALKS {
            entry.set_long_walks(walks);
            return;
        }
        entry
            .lookup_index
            .get_or_init(|| Box::new(derive_shape_lookup_index(&self.shapes, shape)));
    }
    pub(in crate::vm) fn object_property_slot(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<(u32, usize)> {
        let shape = self.object_data(object)?.shape();
        Some((shape, self.property_shape_slot(shape, key)?))
    }
    /// The attributes of `object`'s shape-held property at `slot`, its getter read from the
    /// slot when the shape keeps it there (`SLOT_GETTER`).
    pub(in crate::vm) fn slot_attributes(
        &self,
        object: &Object,
        slot: usize,
    ) -> Option<PropertyAttributes> {
        let attributes = self.shape_slot_attributes(object.shape(), slot)?;
        Some(attributes.attributes(&self.shape.accessors, || {
            self.slot_held_accessors(self.heap.property_get(object, slot))
        }))
    }
    /// Whether a raw slot read of an object whose shape chain made an accessor with a setter
    /// (`ShapeFacts::ACCESSOR_PAIRS`) met a pair cell (`SLOT_ACCESSOR_PAIR`) rather than a
    /// value: only such a slot holds one, and a value's tag rules out most others at once.
    #[inline(always)]
    pub(in crate::vm) fn is_accessor_pair(&self, shape: u32, value: Value) -> bool {
        self.shapes[shape as usize].facts.accessor_pairs()
            && matches!(
                value.heap_reference(),
                Some(crate::value::HeapReference::LegacySlot(_))
            )
            && matches!(self.heap.get(value), Some(Cell::AccessorPair { .. }))
    }
    /// The accessor functions an accessor's slot `value` holds (`ShapeAttributes::slot_accessors`):
    /// those of its pair cell, else the getter it is.
    pub(in crate::vm) fn slot_held_accessors(
        &self,
        value: Option<Value>,
    ) -> super::super::ShapeAccessors {
        match value.and_then(|value| self.heap.get(value)) {
            Some(Cell::AccessorPair { getter, setter }) => (Some(*getter), Some(*setter)),
            _ => (value, None),
        }
    }
    /// The value an accessor's slot holds for `attributes` recorded as `recorded`: its getter
    /// (`SLOT_GETTER`), a new pair cell of its getter and setter (`SLOT_ACCESSOR_PAIR`), or
    /// `undefined` where the shape's accessor table holds them.
    pub(super) fn slot_accessor_value(
        &mut self,
        attributes: PropertyAttributes,
        recorded: super::super::ShapeAttributes,
    ) -> Value {
        if recorded.slot_getter() {
            attributes
                .getter
                .expect("a slot getter record has a getter")
        } else if recorded.slot_accessor_pair() {
            self.heap.alloc(Cell::AccessorPair {
                getter: attributes.getter.expect("a slot pair record has a getter"),
                setter: attributes.setter.expect("a slot pair record has a setter"),
            })
        } else {
            Value::UNDEFINED
        }
    }
    /// Only an undefined data slot can be a retained nil. A raw read
    /// masks accessors as undefined, including still-pending host members.
    pub(in crate::vm) fn retained_nil_slot(&self, data: &Object, slot: usize) -> bool {
        self.heap.property_get(data, slot).is_some_and(Value::is_undefined)
            && self.shape_slot_attributes(data.shape(), slot)
                .and_then(ShapeAttributes::data)
                .is_some()
    }

    /// `object`'s data value at `slot`, as a raw read sees it: `undefined` for an accessor,
    /// whose slot holds its getter or nothing.
    pub(in crate::vm) fn slot_data_value(&self, object: &Object, slot: usize) -> Option<Value> {
        let value = self.heap.property_get(object, slot)?;
        let shape = object.shape();
        if self.shapes[shape as usize].facts.slot_getters()
            && self
                .shape_slot_attributes(shape, slot)
                .is_some_and(ShapeAttributes::slot_getter)
            || self.is_accessor_pair(shape, value)
        {
            return Some(Value::UNDEFINED);
        }
        Some(value)
    }
    pub(in crate::vm) fn shape_slot_attributes(
        &self,
        shape: u32,
        slot: usize,
    ) -> Option<ShapeAttributes> {
        if let Some(index) = self.shapes[shape as usize].lookup_index.get() {
            return Some(index.stored_attributes(slot as u32));
        }
        let layout = &self.shapes[shape as usize];
        if layout.facts.default_attributes() && !self.shape_is_dictionary(shape) {
            return (slot < layout.storage_len()).then_some(DEFAULT_SHAPE_ATTRIBUTES);
        }
        // A non-dictionary shape never changes, so its slot's attributes are a fact of the
        // pair: memoized, a wide accessor object (mobx observables) does not walk its chain
        // at every accessor read.
        if self.shape_is_dictionary(shape) {
            return self.walked_shape_attribute(shape, slot);
        }
        let Ok(key) = u32::try_from(slot) else {
            return self.walked_shape_attribute(shape, slot);
        };
        if let Some(attributes) = self.shape.attribute_memo.get(shape, key) {
            return attributes;
        }
        let attributes = self.walked_shape_attribute(shape, slot);
        self.shape.attribute_memo.record(shape, key, attributes);
        attributes
    }
    #[inline]
    pub fn shape_keys(&self, shape: u32) -> Vec<PropertyKey> {
        self.shape_entries(shape).map(|(key, _)| key).collect()
    }
    /// Moves `parent`'s lookup index to `child`, a cached transition of it the object took, as
    /// `append_shape` moves it to a new child. Otherwise the index stays with the shape that
    /// built it and an object retracing the chain derives one per shape from scratch: the
    /// second wide object of one layout (a 150K-unit string's wrapper, SunSpider tagcloud)
    /// cost time and index memory quadratic in its width.
    pub(super) fn carry_lookup_index(&mut self, parent: u32, child: u32) {
        // The parent's index leaves it either way. Kept on the parent beside a child that
        // already has one, it stays for good: every later build of the same wide layout
        // (an object filled key by key each run) strands one more chain-sized index one
        // shape further up (SunSpider string-unpack-code: +0.23 MB per iteration, peak RSS
        // linear in the run length). Dropping it keeps at most one index per walk.
        let Some(index) = self.shapes[parent as usize].lookup_index.take() else {
            return;
        };
        if self.shapes[child as usize].lookup_index.get().is_some() {
            return;
        }
        let mut steps = smallvec::SmallVec::<[ShapeTransition; 2]>::new();
        let mut current = child;
        while current != parent {
            let shape = &self.shapes[current as usize];
            steps.push(shape.transition);
            current = shape
                .parent()
                .expect("a cached transition descends from its parent");
        }
        if let Some(index) = steps
            .into_iter()
            .rev()
            .try_fold(index, |index, step| index.extended_by(step))
        {
            self.shapes[child as usize].lookup_index = OnceCell::from(index);
        }
    }
}
