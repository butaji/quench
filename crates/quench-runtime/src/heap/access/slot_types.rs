//! What a heap's slot representations record of the values its slots hold, and the
//! admission a native writer's domain takes before it stores raw.
use quench_rows::ShapeId;

use crate::heap::Heap;
use crate::typed_ir::{LayoutSet, Referent, SlotObservation, SlotType, TypeOfValue};
use quench_edge::ShapeId;

impl Heap {
    /// Admit a generated writer's domain before execution. Widening retires readers
    /// and declines the writer before its raw stores; the next admission sees the wider domain.
    pub(crate) fn admit_slot_writes(
        &mut self,
        shape: ShapeId,
        slot: usize,
        writes: crate::typed_ir::Type,
    ) -> bool {
        if slot >= self.properties.shape_length(shape) {
            return false;
        }
        !self.properties.note_slot_type(shape, slot, writes)
    }

    /// Seeds the type of `slot` of `shape` from a declaration (`DeclaredTypes::declared_field`), once
    /// when the add that creates `shape` is recorded. A declared type is a fact only once the slot's
    /// initial value `initial` satisfies it: a field without an initializer (`undefined`) seeds
    /// nothing, and its type is learned from the first real store. A seed joins like any observation:
    /// the stores into the slot still widen it.
    pub(crate) fn seed_declared_slot(
        &mut self,
        shape: ShapeId,
        slot: usize,
        ty: crate::typed_ir::Type,
        initial: crate::Value,
    ) {
        if !self.properties.tracks() || slot >= self.properties.shape_length(shape) {
            return;
        }
        if !crate::typed_ir::Type::immediate(initial).is_subtype(ty) {
            return;
        }
        let _widened = self.properties.note_slot_type(shape, slot, ty);
    }

    /// One observation supplies both the type and layout of a field. A missing
    /// observation authorizes only a tagged value with no layout assumption.
    pub(crate) fn slot_facts(&self, shape: ShapeId, slot: usize) -> SlotObservation {
        self.properties
            .tracked_slot(shape, slot)
            .unwrap_or_else(|| SlotObservation::new(SlotType::Tagged, Referent::Unseen))
    }

    #[quench_macros::test_visible]
    /// The recorded content type, or `Type::ANY` for an untracked or absent slot.
    pub(crate) fn slot_type(&self, shape: ShapeId, slot: usize) -> crate::typed_ir::Type {
        self.slot_facts(shape, slot).ty()
    }

    /// The one layout of every direct object held in the slot, when known.
    pub fn slot_layout(&self, shape: ShapeId, slot: usize) -> Option<LayoutSet> {
        self.slot_facts(shape, slot).layout()
    }

    #[quench_macros::test_visible]
    /// The slots of live object records whose value its owner's representation does not hold
    /// (`ValueArena::slot_observation`): checked against each live value and its current referent;
    /// zero too where representations are not kept.
    pub(crate) fn unrepresented_slots(&self) -> usize {
        if !self.properties.tracks() {
            return 0;
        }
        let mut unrepresented = 0;
        self.object_records.for_each_live(|_, object| {
            let shape = object.exact_shape();
            if shape != object.shape() {
                return;
            }
            for slot in 0..self.properties.shape_length(shape) {
                // SAFETY: an exact, non-dictionary shape holds its registered slots.
                let value = unsafe { self.property_get_flat(object, slot) };
                if !value.is_deleted()
                    && !SlotObservation::new(
                        SlotType::of(value),
                        self.stored_referent_at(shape, slot, value),
                    )
                    .ty()
                        .is_subtype(self.properties.slot_observation(shape, slot).ty())
                {
                    unrepresented += 1;
                }
            }
        });
        unrepresented
    }
}
