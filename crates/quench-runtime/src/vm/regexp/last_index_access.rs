//! RegExp builtins: last index access.

use crate::staged::Strict;
use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;
use crate::staged::Strict;

impl Vm {
    #[inline(always)]
    pub(super) fn cached_last_index(&self, shape: ShapeId) -> Option<SlotIndex> {
        self.regexp.last_index_layouts.iter().find_map(|&(cached, slot)| (cached == shape).then_some(slot))
    }

    /// The slot of `receiver`'s own writable data `lastIndex`, proven once per receiver shape.
    #[inline(always)]
    pub(super) fn regexp_last_index_slot(&mut self, receiver: Value) -> Option<SlotIndex> {
        let shape = self.object_data(receiver)?.shape();
        if let Some(&(_, slot)) = self
            .regexp
            .last_index_layouts
            .iter()
            .find(|(cached, _)| *cached == shape)
        {
            return Some(slot);
        }
        self.regexp_last_index_slot_miss(receiver, shape)
    }

    /// The own writable data `lastIndex` of the RegExp `receiver`: its slot
    /// (`regexp_last_index_slot`) and value, read through one lookup of the RegExp's cell.
    #[inline(always)]
    pub(super) fn regexp_last_index_value(&mut self, receiver: Value) -> Option<(SlotIndex, Value)> {
        let Some(Cell::RegExp { object, .. }) = self.heap.get(receiver) else {
            return None;
        };
        let shape = object.shape();
        if let Some(&(_, slot)) = self
            .regexp
            .last_index_layouts
            .iter()
            .find(|(cached, _)| *cached == shape)
        {
            return Some((slot, self.heap.property_get(object, slot.index())?));
        }
        let slot = self.regexp_last_index_slot_miss(receiver, shape)?;
        Some((
            slot,
            self.heap.property_get(self.object_data(receiver)?, slot.index())?,
        ))
    }

    /// `regexp_last_index_slot` of a shape the layout cache does not hold: the slot of an own
    /// writable data `lastIndex`, cached for `shape`. Out of line, so the hit saves nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn regexp_last_index_slot_miss(
        &mut self,
        receiver: Value,
        shape: ShapeId,
    ) -> Option<SlotIndex> {
        let key = PropertyKey::string(self.atom.runtime.last_index);
        let (_, slot) = self.object_property_slot(receiver, key)?;
        let attributes = self.property_attributes(receiver, key)?;
        if !attributes.writable || attributes.accessor {
            return None;
        }
        remember_shape_proof(
            &mut self.regexp.last_index_layouts,
            REGEXP_RECEIVER_SHAPES,
            (shape, slot),
        );
        Some(slot)
    }

    /// `Get(R, "lastIndex")`, read from its slot when it is an own writable data property.
    pub(super) fn regexp_last_index(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if let Some(slot) = self.regexp_last_index_slot(receiver)
            && let Some(value) = self
                .object_data(receiver)
                .and_then(|object| self.heap.property_get(object, slot.index()))
        {
            return Ok(value);
        }
        self.get_property(p, receiver, self.atom.runtime.last_index)
    }

    /// `Set(R, "lastIndex", value, true)`, stored in its slot when it is an own writable data
    /// property.
    pub(super) fn store_regexp_last_index(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        value: Value,
    ) -> Result<(), JsError> {
        if let Some(slot) = self.regexp_last_index_slot(receiver) {
            self.heap.property_set(receiver, slot.index(), value);
            return Ok(());
        }
        self.set_property_with_program_mode::<Strict>(p, receiver, self.atom.runtime.last_index, value)
    }
}
