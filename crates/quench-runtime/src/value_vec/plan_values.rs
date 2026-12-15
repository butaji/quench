use quench_edge::{Proven, SlotClass, class_of};
use super::*;
use quench_rows::Lattice;
use super::shape_tracking::referent_at;
use quench_edge::ShapeId;
use quench_edge::{Proven, SlotClass, class_of};

impl ValueArena {
    /// Joins the classes and referents of a new object's initial `values` into the slots of
    /// `shape`: the shape's owner chain read once, then one load and compare per slot. `referents`
    /// is each value's referent (`referent_at`).
    #[inline(always)]
    pub(crate) fn note_plan_values(
        &mut self,
        shape: ShapeId,
        values: &[Value],
        referents: &[Referent],
    ) {
        if !self.tracking {
            return;
        }
        debug_assert!(values.len() <= self.shape_length(shape));
        // SAFETY: a plan's shape holds `values.len()` slots, so its owner chain does; every
        // owner names an `owner_types` entry (`slot_owner`).
        let chain = unsafe { *self.shape_chains.get_unchecked(shape.index()) } as usize;
        for (slot, value) in values.iter().copied().enumerate() {
            let owner = unsafe { *self.chain_owners.get_unchecked(chain + slot) };
            let referent = referent_at(referents, slot);
            let class = class_of(value.to_bits());
            if !self.owner_admits(owner, &class, referent) {
                self.widen_owner_type(owner, SlotType::from_class(*class.fact()), referent);
            }
        }
    }

    /// `plan_values_admitted` of the first `len` of the inline values `values` and their referents
    /// `referents`, taken by value so a caller keeps them in registers: no array lives in memory
    /// for the slice.
    #[inline(always)]
    pub(crate) fn inline_plan_values_admitted(
        &self,
        shape: ShapeId,
        values: [Value; INLINE_PROPERTY_COUNT],
        referents: [Referent; INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> bool {
        !self.tracking || self.tracked_inline_values_admitted(shape, values, referents, len)
    }

    #[inline(never)]
    fn tracked_inline_values_admitted(
        &self,
        shape: ShapeId,
        values: [Value; INLINE_PROPERTY_COUNT],
        referents: [Referent; INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> bool {
        self.plan_values_admitted(shape, &values[..len], &referents[..len])
    }

    /// Whether `note_plan_values` of `values` into `shape` would widen nothing, read only, so a
    /// caller that may not call out of line can leave before any effect.
    #[inline(always)]
    pub(crate) fn plan_values_admitted(
        &self,
        shape: ShapeId,
        values: &[Value],
        referents: &[Referent],
    ) -> bool {
        if !self.tracking {
            return true;
        }
        // SAFETY: as `note_plan_values`.
        let chain = unsafe { *self.shape_chains.get_unchecked(shape.index()) } as usize;
        for (slot, value) in values.iter().copied().enumerate() {
            let owner = unsafe { *self.chain_owners.get_unchecked(chain + slot) };
            let class = class_of(value.to_bits());
            if !self.owner_admits(owner, &class, referent_at(referents, slot)) {
                return false;
            }
        }
        true
    }

    /// Whether `owner` already holds `value`'s class, and a `referent` leaves its referent
    /// unchanged: one load of each, no join.
    #[inline(always)]
    fn owner_admits(&self, owner: ShapeId, class: &Proven<SlotClass>, referent: Referent) -> bool {
        // SAFETY: owners name `owner_types` and `owner_referents` entries (`slot_owner`), which
        // the two vectors size alike.
        let (held, held_referent) = unsafe {
            (
                *self.owner_types.get_unchecked(owner.index()),
                *self.owner_referents.get_unchecked(owner.index()),
            )
        };
        held.edge_class().contains(*class.fact()) && held_referent.join(referent) == held_referent
    }

    #[inline(never)]
    fn widen_owner_type(&mut self, owner: ShapeId, incoming: SlotType, referent: Referent) -> bool {
        self.join_owner_type(owner, || incoming, referent)
    }

    /// `note_slot_value` of a slot of a live exact shape, whose owner is read unchecked; whether it
    /// widened.
    ///
    /// # Safety
    /// `shape` is a shape of this arena that holds `slot`.
    #[inline(always)]
    pub(crate) unsafe fn note_exact_slot_word(
        &mut self,
        shape: ShapeId,
        slot: usize,
        value: Value,
        referent: Referent,
    ) -> bool {
        if !self.tracking {
            return false;
        }
        // SAFETY: the caller's contract; a shape's chain holds an owner per slot.
        let owner = unsafe {
            *self
                .chain_owners
                .get_unchecked(*self.shape_chains.get_unchecked(shape.index()) as usize + slot)
        };
        self.join_owner_type(owner, || SlotType::of(value), referent)
    }

    /// Whether a store of `value` at `slot` of the live exact `shape` (`note_exact_slot_word`)
    /// needs no widening, where the slot's owner already holds `value`'s class and `referent`. One
    /// owner lookup and one class test (`SlotType::admits`), no join.
    ///
    /// # Safety
    /// `shape` is a shape of this arena that holds `slot`.
    #[inline(always)]
    pub(crate) unsafe fn held_slot_word(
        &self,
        shape: ShapeId,
        slot: usize,
        value: Value,
        referent: Referent,
    ) -> bool {
        if !self.tracking {
            return true;
        }
        // SAFETY: the caller's contract; a shape's chain holds an owner per slot.
        let owner = unsafe {
            *self
                .chain_owners
                .get_unchecked(*self.shape_chains.get_unchecked(shape.index()) as usize + slot)
        };
        self.owner_admits(owner, &class_of(value.to_bits()), referent)
    }

    /// Joins `value`'s class and `referent` into the representation `owner` names (`slot_owner`,
    /// valid while the shapes are); whether it widened.
    #[inline(always)]
    pub(crate) fn join_slot_owner(
        &mut self,
        owner: ShapeId,
        class: &Proven<SlotClass>,
        referent: Referent,
    ) -> bool {
        self.tracking
            && self.join_owner_type(owner, || SlotType::from_class(*class.fact()), referent)
    }
}
