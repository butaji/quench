//! Shape-memoized enumerable keys: the keys and slots an object's shape answers, and the eligibility tests.

use super::*;
use quench_rows::SlotIndex;

impl Vm {
    /// EnumerableOwnProperties(O, key) for an object whose string keys all live in its shape
    /// (not a Proxy, array, typed array or module namespace): enumerability is read from the
    /// shape in OrdinaryOwnPropertyKeys order, without key strings or descriptor objects.
    /// `None` sends every other object through the generic path.
    pub(in crate::vm) fn shape_enumerable_keys(&self, object: Value) -> Option<EnumerableKeys<Atom>> {
        if let Some(slots) = self.shape_enumerable_slots(object) {
            return Some(slots.iter().map(|(atom, _)| *atom).collect());
        }
        self.shape_enumerable_key_walk(object).map(|slots| {
            EnumerableKeys::from_vec(slots.into_iter().map(|(atom, _)| atom).collect())
        })
    }

    /// The own enumerable string keys of `object` as atoms, in OrdinaryOwnPropertyKeys order,
    /// memoized per shape (`enumerable_key_table`). Shapes never change, so an entry holds for
    /// the shape's life; compaction and `retire_dependency` clear the table. `None` for
    /// every object `shape_enumerable_slots` declines (Proxy, array, typed array, String
    /// wrapper, module namespace, side descriptors, dictionary shapes), which keep the general path.
    pub(crate) fn own_enumerable_keys_cached(
        &mut self,
        object: Value,
    ) -> Option<std::rc::Rc<[Atom]>> {
        // A memo entry was made from an object its shape answers for; a Proxy, array or other
        // exotic object can carry the same shape (a Proxy's record keeps the empty root shape),
        // so the test comes before the lookup, not only before the fill.
        if !self.shape_lists_enumerable_keys(object) {
            return None;
        }
        let data = self.object_data(object)?;
        let shape = data.shape();
        if data.has_side_descriptors(self.heap.extras_arena()) || self.shape_is_dictionary(shape) {
            return None;
        }
        if let Some(keys) = self.shape.enumerable_key_table.get(shape) {
            return Some(keys.atoms.clone());
        }
        let atoms: std::rc::Rc<[Atom]> = self
            .shape_enumerable_slots(object)?
            .iter()
            .map(|&(atom, _)| atom)
            .collect();
        self.shape.enumerable_key_table.insert(shape, atoms.clone());
        Some(atoms)
    }

    /// `shape_enumerable_keys` with each key's slot, for an object whose shape alone decides
    /// them (`enumerable_key_memo`): a non-dictionary shape without side-table descriptors.
    pub(in crate::vm) fn shape_enumerable_slots(
        &self,
        object: Value,
    ) -> Option<super::super::enumerable_key_memo::EnumerableSlots> {
        if !self.shape_lists_enumerable_keys(object) {
            return None;
        }
        let data = self.object_data(object)?;
        if data.has_side_descriptors(self.heap.extras_arena()) || self.shape_is_dictionary(data.shape()) {
            return None;
        }
        self.shape_enumerable_slots_checked(object, data)
    }

    /// `shape_enumerable_slots` for `object`, whose record `data` the caller has read and held to
    /// its eligibility checks already (`shape_lists_enumerable_keys`, no side descriptors, no
    /// dictionary shape): the memo, or a walk of its named slots on a miss. No check and no
    /// record lookup repeats, so a caller that checked the object once (`adopt_source_shape`)
    /// reads its slots through this.
    pub(in crate::vm) fn shape_enumerable_slots_checked(
        &self,
        object: Value,
        data: &Object,
    ) -> Option<super::super::enumerable_key_memo::EnumerableSlots> {
        let shape = data.shape();
        if let Some(slots) = self.shape.enumerable_keys.get(shape) {
            return Some(slots);
        }
        let entries = self
            .own_named_slots(object)
            .into_iter()
            .filter(|&(atom, slot)| self.own_slot_enumerable(object, atom, slot))
            .map(|(atom, slot)| (atom, slot.word()))
            .collect::<Vec<(Atom, u32)>>();
        let storage_len = self.shapes[shape.index()].storage_len();
        let slots = super::super::enumerable_key_memo::EnumerableSlots::new(entries.into(), storage_len);
        self.shape.enumerable_keys.record(shape, slots.clone());
        Some(slots)
    }

    /// Whether `object`'s string keys all live in its shape: no Proxy, array, typed array,
    /// String wrapper or module namespace, and no element in its indexed store.
    pub(in crate::vm) fn shape_lists_enumerable_keys(&self, object: Value) -> bool {
        !matches!(
            self.heap.get(object),
            Some(Cell::Proxy { .. } | Cell::TypedArray { .. })
        ) && self.heap.array(object).is_none()
            && self.string_wrapper_primitive(object).is_none()
            && !self.holds_index_keys(object)
            && self
                .object_data(object)
                .is_some_and(|data| !data.is_module_namespace(self.heap.extras_arena()))
    }

    /// The enumerable own string keys of `object` with their slots, in OrdinaryOwnPropertyKeys
    /// order, each slot read once (`own_named_slots`) and its enumerability from that slot's
    /// attributes (`own_slot_enumerable`), which no second resolve of the key repeats.
    pub(super) fn shape_enumerable_key_walk(&self, object: Value) -> Option<Vec<(Atom, SlotIndex)>> {
        if !self.shape_lists_enumerable_keys(object) {
            return None;
        }
        Some(
            self.own_named_slots(object)
                .into_iter()
                .filter(|&(atom, slot)| self.own_slot_enumerable(object, atom, slot))
                .collect(),
        )
    }

}
