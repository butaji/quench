//! The plain listing path: Object.keys, Object.values and Object.entries of an object whose shape answers them.

use super::*;
use quench_rows::SlotIndex;

impl Vm {
impl Vm {
    /// EnumerableOwnProperties of an object whose shape answers it: `Object.keys` takes the key
    /// memo first (`plain_key_list`), `Object.values` and `Object.entries` the shape's data items
    /// (`shape_enumerable_data_items`). No guest code runs and nothing raises. `None` leaves
    /// Proxies, accessors and every other object to the general path.
    pub fn plain_enumerable_own_properties(
        &mut self,
        object: Value,
        kind: EnumerableOwnPropertyKind,
    ) -> Option<Value> {
        if kind == EnumerableOwnPropertyKind::Key {
            return self.plain_key_list(object);
        }
        self.shape_enumerable_data_items(object, kind)
    }

    /// `Object.keys` of an object whose shape answers it: the memoized key strings of its shape
    /// (`plain_object_keys`) on a hit, else the shape's enumerable keys made into strings.
    pub(super) fn plain_key_list(&mut self, object: Value) -> Option<Value> {
        if let Some(keys) = self.plain_object_keys(object) {
            return Some(keys);
        }
        // The shape's key strings, made once per shape, copied into the result in one part; the
        // allocation does not collect, so the memo's strings stay live through the copy.
        if let Some(keys) = self.own_enumerable_key_values_cached(object) {
            return Some(self.array_of(&keys));
        }
        let keys: EnumerableKeys<Value> = self
            .shape_enumerable_keys(object)?
            .into_iter()
            .map(|atom| self.atom_string(atom))
            .collect();
        Some(self.array_of(&keys))
    }

    /// `Object.keys(object)` with each key's value, where reading them runs no guest code: an
    /// object whose enumerable own keys its shape lists (`shape_enumerable_slots`), each a data
    /// property, each key as its text. `None` leaves the reads to guest order.
    pub(crate) fn plain_enumerable_entries(&self, object: Value) -> Option<Vec<(String, Value)>> {
        let slots = self.shape_enumerable_slots(object)?;
        let data = self.object_data(object)?;
        slots
            .iter()
            .map(|&(atom, slot)| {
                let slot = SlotIndex::from_word(slot);
                if self.slot_attributes(data, slot)?.accessor {
                    return None;
                }
                Some((
                    self.atom_value(atom).host_string().to_owned(),
                    self.heap.property_get(data, slot.index())?,
                ))
            })
            .collect()
    }

    /// `Object.values` or `Object.entries` of an object whose enumerable keys its shape lists
    /// (`shape_enumerable_slots`), all data properties: each value is a slot read, observing
    /// nothing. Each item is kept in the call roots while the next allocates. `None` leaves
    /// keys, accessors and every other object to the general path.
    pub(super) fn shape_enumerable_data_items(
        &mut self,
        object: Value,
        kind: EnumerableOwnPropertyKind,
    ) -> Option<Value> {
        let slots = self.shape_enumerable_slots(object)?;
        let data = self.object_data(object)?;
        let values = self.enumerable_slot_values(data, &slots)?;
        let start = self.active.call_roots.len();
        self.active.call_roots.push(object);
        let mut items = smallvec::SmallVec::<[Value; 8]>::with_capacity(values.len());
        for (&(atom, _), value) in slots.iter().zip(values) {
            let item = match kind {
                EnumerableOwnPropertyKind::KeyValue => {
                    let key = self.atom_string(atom);
                    self.active.call_roots.push(key);
                    self.array_of(&[key, value])
                }
                _ => value,
            };
            self.active.call_roots.push(item);
            items.push(item);
        }
        let result = self.array_of(&items);
        self.active.call_roots.truncate(start);
        Some(result)
    }

    /// The value of each enumerable slot of `data` in slot order, or `None` where a slot holds an
    /// accessor. A shape whose chain added no accessor (`shape_may_have_accessors`) holds data
    /// properties only, so no slot needs its attributes read.
    pub(super) fn enumerable_slot_values(
        &self,
        data: &Object,
        slots: &super::super::enumerable_key_memo::EnumerableSlots,
    ) -> Option<smallvec::SmallVec<[Value; 8]>> {
        let data_only = !self.shape_may_have_accessors(data.shape());
        slots
            .iter()
            .map(|&(_, slot)| {
                let slot = SlotIndex::from_word(slot);
                (data_only
                    || self
                        .slot_attributes(data, slot)
                        .is_some_and(|attributes| !attributes.accessor))
                .then(|| self.heap.property_get(data, slot.index()))
                .flatten()
            })
            .collect()
    }

}
