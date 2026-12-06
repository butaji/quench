//! RegExp builtins: last index access.

use super::*;

impl Vm {
    /// The slot of `receiver`'s own writable data `lastIndex`, proven once per receiver shape.
    #[inline(always)]
    pub(super) fn regexp_last_index_slot(&mut self, receiver: Value) -> Option<usize> {
        let shape = self.object_data(receiver)?.shape();
        if let Some(&(_, slot)) = self
            .regexp_last_index_layouts
            .iter()
            .find(|(cached, _)| *cached == shape)
        {
            return Some(slot as usize);
        }
        self.regexp_last_index_slot_miss(receiver, shape)
    }

    /// The own writable data `lastIndex` of the RegExp `receiver`: its slot
    /// (`regexp_last_index_slot`) and value, read through one lookup of the RegExp's cell.
    #[inline(always)]
    pub(super) fn regexp_last_index_value(&mut self, receiver: Value) -> Option<(usize, Value)> {
        let Some(Cell::RegExp { object, .. }) = self.core.heap.get(receiver) else {
            return None;
        };
        let shape = object.shape();
        if let Some(&(_, slot)) = self
            .regexp_last_index_layouts
            .iter()
            .find(|(cached, _)| *cached == shape)
        {
            return Some((
                slot as usize,
                self.core.heap.property_get(object, slot as usize)?,
            ));
        }
        let slot = self.regexp_last_index_slot_miss(receiver, shape)?;
        Some((
            slot,
            self.core
                .heap
                .property_get(self.object_data(receiver)?, slot)?,
        ))
    }

    /// `regexp_last_index_slot` of a shape the layout cache does not hold: the slot of an own
    /// writable data `lastIndex`, cached for `shape`. Out of line, so the hit saves nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn regexp_last_index_slot_miss(
        &mut self,
        receiver: Value,
        shape: u32,
    ) -> Option<usize> {
        let key = PropertyKey::string(self.atom_state.runtime_atoms.last_index);
        let (_, slot) = self.object_property_slot(receiver, key)?;
        let attributes = self.property_attributes(receiver, key)?;
        if !attributes.writable || attributes.accessor {
            return None;
        }
        remember_shape_proof(
            &mut self.string_state.regexp_last_index_layouts,
            REGEXP_RECEIVER_SHAPES,
            (shape, slot as u32),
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
                .and_then(|object| self.core.heap.property_get(object, slot))
        {
            return Ok(value);
        }
        self.get_property(p, receiver, self.atom_state.runtime_atoms.last_index)
    }

    /// `Set(R, "lastIndex", value, true)`, stored in its slot when it is an own writable data
    /// property no method cache can observe.
    pub(super) fn store_regexp_last_index(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        value: Value,
    ) -> Result<(), JsError> {
        let last_index = self.atom_state.runtime_atoms.last_index;
        if !self.method_caches_may_name(last_index)
            && let Some(slot) = self.regexp_last_index_slot(receiver)
        {
            self.core.heap.property_set(receiver, slot, value);
            return Ok(());
        }
        self.set_property_with_program_mode(p, receiver, last_index, value, true)
    }
}
