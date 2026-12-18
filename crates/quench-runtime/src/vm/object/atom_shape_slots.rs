//! Atom class facts, shape slot lookups and slot attributes.

use quench_rows::SlotIndex;

use super::*;
use crate::vm::static_atoms;
use quench_edge::ShapeId;

/// The class slot of a dynamic atom: static atoms classify by table, the rest by `classes`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn dynamic_class_slot(atom: Atom) -> Option<usize> {
    atom.index().checked_sub(static_atoms::COUNT)
}

/// The classification of `name`, from its text alone: the static table holds these for the
/// static names, and `derive_atom_class` for the rest.
pub(in crate::vm) const fn class_bits(name: &str, canonical_numeric: bool) -> u8 {
    let mut bits = 0;
    if static_atoms::starts_with(name, PRIVATE_NAME_PREFIX) {
        bits |= AtomClass::PRIVATE;
    }
    if canonical_numeric {
        bits |= AtomClass::TYPED_ARRAY_INDEX;
    }
    if static_atoms::str_eq(name, "caller") || static_atoms::str_eq(name, "arguments") {
        bits |= AtomClass::RESTRICTED_FUNCTION_PROPERTY;
    }
    if is_virtual_field_name(name) {
        bits |= AtomClass::VIRTUAL_FIELD;
    }
    if static_atoms::starts_with(name, "\0") {
        bits |= AtomClass::INTERNAL;
    }
    if static_atoms::contains(name, crate::bytecode::SELF_BINDING_MARKER) {
        bits |= AtomClass::SELF_BINDING;
    }
    bits
}

const fn is_virtual_field_name(name: &str) -> bool {
    const NAMES: [&str; 5] = ["length", "size", "byteLength", "byteOffset", "buffer"];
    let mut at = 0;
    while at < NAMES.len() {
        if static_atoms::str_eq(name, NAMES[at]) {
            return true;
        }
        at += 1;
    }
    false
}

impl Vm {
    /// An index is always classified at registration. Asking only about
    /// indices never forces a numeric parse of an unrelated name.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn is_array_index_atom(&self, atom: Atom) -> bool {
        // A static name is never an index: its class holds no `ARRAY_INDEX` bit.
        dynamic_class_slot(atom).is_some_and(|slot| {
            self.atom.classes[slot]
                .get()
                .is_some_and(|class| class.contains(AtomClass::ARRAY_INDEX))
        })
    }

    /// Name-derived property classes: static atoms from their table, others computed from the
    /// atom text once per atom.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn atom_class(&self, atom: Atom) -> AtomClass {
        match dynamic_class_slot(atom) {
            None => AtomClass::from_bits(static_atoms::class_bits_of(atom)),
            Some(slot) => self.atom.classes[slot]
                .get()
                .unwrap_or_else(|| self.derive_atom_class(atom)),
        }
    }

    #[cold]
    #[inline(never)]
    fn derive_atom_class(&self, atom: Atom) -> AtomClass {
        let name = self.atom_name(atom);
        let canonical_numeric = !matches!(
            Self::typed_array_index_key(name),
            super::super::object_descriptors::TypedArrayIndexKey::NotCanonical
        );
        let class = AtomClass::from_bits(class_bits(name, canonical_numeric));
        if let Some(slot) = dynamic_class_slot(atom) {
            self.atom.classes[slot].set(Some(class));
        }
        class
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_private_name(&self, atom: Atom) -> bool {
        self.atom_class(atom).contains(AtomClass::PRIVATE)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn shape_slot(&self, shape: ShapeId, atom: Atom) -> Option<SlotIndex> {
        self.property_shape_slot(shape, PropertyKey::string(atom))
    }
    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn property_shape_slot(
        &self,
        shape: ShapeId,
        key: PropertyKey,
    ) -> Option<SlotIndex> {
        // A shape's lookup index, once it has one, is the home of its key -> slot facts; the
        // memo stands in only for index-less shapes, so a wide object's keys never evict them.
        let entry = &self.shapes[shape.index()];
        if let Some(index) = entry.lookup_index.get() {
            return index.slot(key).map(SlotIndex::from_word);
        }
        if entry.is_dictionary() {
            return self
                .shape_lookup_index(shape)
                .slot(key)
                .map(SlotIndex::from_word);
        }
        if self.shape.transitions.excludes_chain_key(key) {
            return None;
        }
        if let Some(slot) = self.shape.slot_memo.get(shape, key) {
            return slot.map(SlotIndex::from_word);
        }
        let slot = self.walked_property_shape_slot(shape, key);
        self.shape.slot_memo.record(shape, key, slot.map(SlotIndex::word));
        slot
    }
    /// `property_shape_slot` of a non-dictionary shape, from its lookup index or its chain.
    pub(super) fn walked_property_shape_slot(
        &self,
        shape: ShapeId,
        key: PropertyKey,
    ) -> Option<SlotIndex> {
        if let Some(index) = self.shapes[shape.index()].lookup_index.get() {
            return index.slot(key).map(SlotIndex::from_word);
        }
        // A key is only ever added to a shape that lacks it (`transition_data_property_shape`),
        // so a recorded add of `key` proves its absence without the walk. Objects that build
        // the same wide layout one key at a time (`__importStar`, decoded records) ask exactly
        // this on every intermediate shape; walking would also earn each of those shapes a
        // lookup index the size of its chain.
        if self.shapes[shape.index()].storage_len() >= SHAPE_INDEX_WALK_DISTANCE
            && self
                .shape
                .transitions
                .get(
                    &self.shapes,
                    shape,
                    ShapeTransitionKey::Add(key, AddAttributes::data(DEFAULT_DATA_ATTRIBUTES)),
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
    fn walk_shape_chain_for_key(
        &self,
        shape: ShapeId,
        key: PropertyKey,
    ) -> (Option<SlotIndex>, usize) {
        let mut current = Some(shape);
        let mut distance = 0;
        let slot = loop {
            let Some(id) = current else {
                break None;
            };
            let shape = &self.shapes[id.index()];
            match shape.transition {
                ShapeTransition::Add {
                    key: candidate,
                    slot,
                    ..
                } if candidate == key => break Some(slot),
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
    pub(in crate::vm) fn note_long_shape_walk(&self, shape: ShapeId) {
        let entry = &self.shapes[shape.index()];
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
    ) -> Option<(ShapeId, SlotIndex)> {
        let shape = self.object_data(object)?.shape();
        Some((shape, self.property_shape_slot(shape, key)?))
    }
    /// The attributes of `object`'s shape-held property at `slot`, its getter read from the
    /// slot when the shape keeps it there (`SLOT_GETTER`).
    pub(in crate::vm) fn slot_attributes(
        &self,
        object: &Object,
        slot: SlotIndex,
    ) -> Option<PropertyAttributes> {
        let attributes = self.shape_slot_attributes(object.shape(), slot)?;
        Some(attributes.attributes(&self.shape.accessors, || {
            self.slot_held_accessors(attributes, self.heap.property_get(object, slot.index()))
        }))
    }
    /// The shape proves the slot represents two endpoints. One function
    /// serving both roles is its own pair, including after snapshot restore.
    #[inline]
    pub(in crate::vm) fn accessor_pair(&self, held: Value) -> (Value, Value) {
        match self.heap.get(held) {
            Some(Cell::AccessorPair { getter, setter }) => (*getter, *setter),
            _ => (held, held),
        }
    }

    pub(in crate::vm) fn slot_held_accessors(
        &self,
        attributes: ShapeAttributes,
        held: Option<Value>,
    ) -> super::super::ShapeAccessors {
        match held {
            Some(value) if attributes.slot_accessor_pair() => {
                let (getter, setter) = self.accessor_pair(value);
                (Some(getter), Some(setter))
            }
            _ => (held, None),
        }
    }

    /// Only distinct endpoints require a separate traced cell.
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
            let getter = attributes.getter.expect("a slot pair record has a getter");
            let setter = attributes.setter.expect("a slot pair record has a setter");
            if getter == setter {
                getter
            } else {
                self.heap.alloc(Cell::AccessorPair { getter, setter })
            }
        } else {
            Value::UNDEFINED
        }
    }
    /// Only an undefined data slot can be a retained nil. A raw read
    /// masks accessors as undefined, including still-pending host members.
    pub(in crate::vm) fn retained_nil_slot(&self, data: &Object, slot: SlotIndex) -> bool {
        self.heap.property_get(data, slot.index()).is_some_and(Value::is_undefined)
            && self.shape_slot_attributes(data.shape(), slot)
                .and_then(ShapeAttributes::data)
                .is_some()
    }

    /// `object`'s data value at `slot`, as a raw read sees it: `undefined` for an accessor,
    /// whose slot holds its getter or nothing.
    pub(in crate::vm) fn slot_data_value(&self, object: &Object, slot: SlotIndex) -> Option<Value> {
        let value = self.heap.property_get(object, slot.index())?;
        if self.slot_holds_accessor(object, slot) {
            return Some(Value::UNDEFINED);
        }
        Some(value)
    }
    pub(in crate::vm) fn shape_slot_attributes(
        &self,
        shape: ShapeId,
        slot: SlotIndex,
    ) -> Option<ShapeAttributes> {
        if let Some(index) = self.shapes[shape.index()].lookup_index.get() {
            return Some(index.stored_attributes(slot.word()));
        }
        let layout = &self.shapes[shape.index()];
        if layout.facts.default_attributes() && !self.shape_is_dictionary(shape) {
            return (slot.index() < layout.storage_len()).then_some(DEFAULT_SHAPE_ATTRIBUTES);
        }
        // A non-dictionary shape never changes, so its slot's attributes are a fact of the
        // pair: memoized, a wide accessor object (mobx observables) does not walk its chain
        // at every accessor read.
        if self.shape_is_dictionary(shape) {
            return self.walked_shape_attribute(shape, slot);
        }
        let key = slot.word();
        if let Some(attributes) = self.shape.attribute_memo.get(shape, key) {
            return attributes;
        }
        let attributes = self.walked_shape_attribute(shape, slot);
        self.shape.attribute_memo.record(shape, key, attributes);
        attributes
    }
    #[inline]
    pub fn shape_keys(&self, shape: ShapeId) -> Vec<PropertyKey> {
        self.shape_entries(shape).map(|(key, _)| key).collect()
    }
    /// Moves `parent`'s lookup index to `child`, a cached transition of it the object took, as
    /// `append_shape` moves it to a new child. Otherwise the index stays with the shape that
    /// built it and an object retracing the chain derives one per shape from scratch: the
    /// second wide object of one layout (a 150K-unit string's wrapper, SunSpider tagcloud)
    /// cost time and index memory quadratic in its width.
    pub(super) fn carry_lookup_index(&mut self, parent: ShapeId, child: ShapeId) {
        // The parent's index leaves it either way. Kept on the parent beside a child that
        // already has one, it stays for good: every later build of the same wide layout
        // (an object filled key by key each run) strands one more chain-sized index one
        // shape further up (SunSpider string-unpack-code: +0.23 MB per iteration, peak RSS
        // linear in the run length). Dropping it keeps at most one index per walk.
        let Some(index) = self.shapes[parent.index()].lookup_index.take() else {
            return;
        };
        if self.shapes[child.index()].lookup_index.get().is_some() {
            return;
        }
        let mut steps = smallvec::SmallVec::<[ShapeTransition; 2]>::new();
        let mut current = child;
        while current != parent {
            let shape = &self.shapes[current.index()];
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
            self.shapes[child.index()].lookup_index = OnceCell::from(index);
        }
    }
}
