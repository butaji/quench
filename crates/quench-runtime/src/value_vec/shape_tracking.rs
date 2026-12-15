//! Value arena storage: shape tracking.

use super::*;
use quench_edge::ShapeId;
use quench_rows::Lattice;
use quench_edge::{Proven, SlotClass, class_of};

/// The referent of `values[index]` where the caller passed `referents`: the heap names the
/// referents of a slice only when some value is a direct object, and an empty slice means every
/// referent is `Unseen`.
pub(super) fn referent_at(referents: &[Referent], index: usize) -> Referent {
    referents.get(index).copied().unwrap_or(Referent::Unseen)
}

impl ValueArena {
    #[inline(always)]
    pub(crate) fn note_prototype_shape_mutation(&mut self) {
        self.prototype_shape_mutations = self.prototype_shape_mutations.wrapping_add(1);
    }

    #[inline]
    pub(crate) fn prototype_shape_mutations(&self) -> u64 {
        self.prototype_shape_mutations
    }

    pub(crate) fn register_shape(&mut self, shape: ShapeId, length: usize) {
        deps::retire(space::SHAPE, shape.raw());
        assert!(shape.raw() < SHAPE_LIMIT, "object shape table exhausted");
        assert!(
            length <= u32::MAX as usize,
            "object has too many properties"
        );
        let index = shape.index();
        if self.shape_lengths.len() <= index {
            self.shape_lengths.resize(index + 1, 0);
        }
        self.shape_lengths[index] = length as u32;
    }

    pub(crate) fn reset_shapes(&mut self) {
        self.widened_shapes.clear();
        deps::reset(space::SHAPE);
        deps::reset(space::SLOT);
        self.tracking = false;
        self.shape_lengths.clear();
        self.shape_lengths.push(0);
        self.shape_chains.clear();
        self.chain_owners.clear();
        self.owner_types.clear();
        self.owner_referents.clear();
        self.owner_epoch += 1;
    }

    /// Registers `shape`, of `length` slots, made from `parent` (of `parent_length`): one slot
    /// longer extends the parent's chain, owning the new slot, sharing the chain where the
    /// parent's is its end; as long shares it; anything else owns every slot itself.
    pub(crate) fn register_derived_shape(
        &mut self,
        shape: ShapeId,
        length: usize,
        parent: Option<(ShapeId, usize)>,
    ) {
        self.register_shape(shape, length);
        // Owners serve only kept representations; tracking's start registers every shape.
        if !self.tracking {
            return;
        }
        let index = shape.index();
        if self.shape_chains.len() <= index {
            self.shape_chains.resize(index + 1, 0);
            self.owner_types.resize(index + 1, SlotType::None);
            self.owner_referents.resize(index + 1, Referent::Unseen);
        }
        deps::retire(space::SLOT, shape.raw());
        self.owner_types[index] = SlotType::None;
        self.owner_referents[index] = Referent::Unseen;
        self.owner_epoch += 1;
        let chain = self.append_owner_chain(shape, length, parent);
        self.shape_chains[index] = u32::try_from(chain).expect("slot owner chains fit u32");
    }

    /// The start in `chain_owners` of `shape`'s owner chain of `length` slots, appended past the
    /// existing chains unless its parent's chain covers all but its last slot (then shared).
    fn append_owner_chain(
        &mut self,
        shape: ShapeId,
        length: usize,
        parent: Option<(ShapeId, usize)>,
    ) -> usize {
        // A parent's chain covers its length once registered; one that does not (a parent the
        // heap never registered at that length) lends no owners, and the child owns its slots.
        let covered = parent.filter(|(parent, parent_length)| {
            self.shape_chains
                .get(parent.index())
                .is_some_and(|base| *base as usize + parent_length <= self.chain_owners.len())
        });
        match covered {
            Some((parent, parent_length)) if length == parent_length => {
                self.shape_chains[parent.index()] as usize
            }
            Some((parent, parent_length)) if length == parent_length + 1 => {
                let base = self.shape_chains[parent.index()] as usize;
                if self.chain_owners.len() != base + parent_length {
                    let start = self.chain_owners.len();
                    self.chain_owners
                        .extend_from_within(base..base + parent_length);
                    self.chain_owners.push(shape);
                    start
                } else {
                    self.chain_owners.push(shape);
                    base
                }
            }
            _ => {
                let start = self.chain_owners.len();
                self.chain_owners.extend(std::iter::repeat_n(shape, length));
                start
            }
        }
    }

    /// Observes a write of `value`, whose referent is `referent`, to `slot` of an object of
    /// `shape`, where the shape holds the slot (an ordinary shape's; a dictionary's holds none of
    /// its own).
    #[inline(always)]
    pub(crate) fn note_shape_value(
        &mut self,
        shape: ShapeId,
        slot: usize,
        value: Value,
        referent: Referent,
    ) {
        if self.tracking && slot < self.shape_length(shape) && !value.is_deleted() {
            self.note_slot_value(shape, slot, value, referent);
        }
    }

    /// Observes an object's initial values, slot by slot, with the referents `referents` names
    /// (`referent_at`).
    pub(crate) fn note_shape_values(
        &mut self,
        shape: ShapeId,
        values: &[Value],
        referents: &[Referent],
    ) {
        if !self.tracking {
            return;
        }
        for (slot, value) in values.iter().copied().enumerate() {
            self.note_shape_value(shape, slot, value, referent_at(referents, slot));
        }
    }

    /// Starts joining writes' classes from none: the caller joins what live objects hold.
    pub(crate) fn track(&mut self) {
        deps::reset(space::SLOT);
        self.tracking = true;
        self.owner_types.fill(SlotType::None);
        self.owner_referents.fill(Referent::Unseen);
        self.departed_shapes.clear();
        self.owner_epoch += 1;
    }

    /// The epoch of the owners' types (`owner_epoch`): an `encodings_match` proof holds while it is current.
    #[inline]
    pub(crate) fn owner_epoch(&self) -> u64 {
        self.owner_epoch
    }

    /// Whether the first `len` slots of an object of `source` shape and of `target` shape are both
    /// `len` slots long; every slot word is a tagged value, so they encode alike. The proof holds
    /// under the current `owner_epoch`.
    pub(crate) fn encodings_match(&self, source: ShapeId, target: ShapeId, len: usize) -> bool {
        self.shape_length(source) == len && self.shape_length(target) == len
    }

    /// Whether writes join their values' classes.
    #[inline]
    pub(crate) fn tracks(&self) -> bool {
        self.tracking
    }

    /// The slots `shape`'s objects store.
    #[inline]
    pub(crate) fn shape_length(&self, shape: ShapeId) -> usize {
        self.shape_lengths
            .get(shape.index())
            .map_or(0, |length| *length as usize)
    }

    /// The shape that added `slot` of `shape`'s objects, whose representation it shares.
    #[inline]
    pub(crate) fn slot_owner(&self, shape: ShapeId, slot: usize) -> ShapeId {
        self.chain_owners[self.shape_chains[shape.index()] as usize + slot]
    }

    /// The type every value `slot` of `shape` holds is of, while tracking (`owner_types`).
    #[inline(always)]
    pub(crate) fn slot_observation(&self, shape: ShapeId, slot: usize) -> SlotObservation {
        let owner = self.slot_owner(shape, slot).index();
        let referent = match self.owner_referents[owner] {
            Referent::Layouts { shape: id, .. } | Referent::Shape(id)
                if self.departed_shapes.contains(id.index()) => Referent::Mixed,
            held => held,
        };
        SlotObservation::new(self.owner_types[owner], referent)
    }

    /// Whether `slot` of `shape`'s objects has an owner whose referent is already `Mixed`, which
    /// every join keeps (`join_owner_type`): a store then needs no referent read. An out-of-range
    /// slot answers false, as it has no owner.
    #[inline(always)]
    pub(crate) fn owner_mixed(&self, shape: ShapeId, slot: usize) -> bool {
        slot < self.shape_length(shape)
            && self.owner_referents[self.slot_owner(shape, slot).index()] == Referent::Mixed
    }

    /// What can be published now. A layout change can leave the shape intact.
    /// Read this at both planning and subscription so neither can revive an old layout.
    pub(crate) fn tracked_slot(&self, shape: ShapeId, slot: usize) -> Option<SlotObservation> {
        if !self.tracking || slot >= self.shape_length(shape) {
            return None;
        }
        let observed = self.slot_observation(shape, slot);
        Some(match observed.referent() {
            Referent::Layouts { shape, .. } if crate::heap::Object::layout_unstable(shape) => {
                SlotObservation::new(observed.class(), Referent::Shape(shape))
            }
            Referent::Unseen | Referent::Layouts { .. } | Referent::Shape(_) | Referent::Mixed => observed,
        })
    }

    /// The stamp that observes the next departure from this shape, not the contents of its slots; `None` where the
    /// table holds no such shape. The caller must establish its target-shape assumption before recording it.
    pub(crate) fn record_shape(&self, shape: ShapeId) -> Option<quench_rows::Stamp> {
        (shape.index() < self.shape_lengths.len())
            .then(|| deps::current_stamp(quench_rows::Dep::owner(space::SHAPE, shape.raw())))
    }

    /// Observe the next departure from this shape, not the contents of its slots.
    /// The caller must establish its target-shape assumption before subscribing.
    pub(crate) fn subscribe_shape(
        &mut self,
        shape: ShapeId,
        code: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        if shape.index() >= self.shape_lengths.len() {
            return false;
        }
        deps::subscribe(space::SHAPE, shape.raw(), code)
    }

    #[inline(always)]
    pub(crate) fn note_shape_transition(&mut self, previous: ShapeId, next: ShapeId) {
        if previous != next {
            // Retiring existing readers alone would let a later reader subscribe to
            // the old shape, even if the referent changed without a slot write.
            if self.tracking && previous.index() < self.shape_lengths.len() {
                self.departed_shapes.insert_growing(previous.index());
            }
            crate::heap::Object::retire_shape_layout(previous);
        }
    }

    /// Joins `value`'s class and `referent` into `slot` of `shape`'s representation; whether it
    /// widened. Only a widening is out of line (`widen_owner`): an untracked store is the test alone.
    #[inline(always)]
    pub(crate) fn note_slot_value(
        &mut self,
        shape: ShapeId,
        slot: usize,
        value: Value,
        referent: Referent,
    ) -> bool {
        self.tracking && self.note_slot_class(shape, slot, &class_of(value.to_bits()), referent)
    }

    /// `note_slot_value` of a value whose class `class` is proved (`class_of`): the store edge
    /// proves it once and every join and admission reads the proof.
    #[inline(always)]
    pub(crate) fn note_slot_class(
        &mut self,
        shape: ShapeId,
        slot: usize,
        class: &Proven<SlotClass>,
        referent: Referent,
    ) -> bool {
        self.tracking && {
            let owner = self.slot_owner(shape, slot);
            self.join_slot_owner(owner, class, referent)
        }
    }

    #[inline(never)]
    pub(super) fn widen_owner(&mut self, owner: ShapeId, class: SlotType, referent: Referent) -> bool {
        self.owner_epoch += 1;
        deps::retire(space::SLOT, owner.raw());
        self.owner_types[owner.index()] = class;
        self.owner_referents[owner.index()] = referent;
        true
    }

    /// Admits the possible writes of a no-reentry raw slot capability before exposing it.
    pub(crate) fn note_slot_type(
        &mut self,
        shape: ShapeId,
        slot: usize,
        ty: crate::typed_ir::Type,
    ) -> bool {
        if !self.tracking {
            return false;
        }
        let owner = self.slot_owner(shape, slot);
        let class = SlotType::from_type(ty);
        self.join_owner_type(owner, || class, Referent::unread_class(class))
    }

    /// Joins `incoming` into the slot type `owner` holds and `referent` into its referent; whether
    /// either widened. A widening of either retires the owner's readers (`widen_owner`).
    #[inline(always)]
    pub(super) fn join_owner_type(
        &mut self,
        owner: ShapeId,
        incoming: impl FnOnce() -> SlotType,
        referent: Referent,
    ) -> bool {
        debug_assert!(owner.index() < self.owner_types.len());
        // SAFETY: owners come from `chain_owners`, which only names shapes `owner_types` covers, and
        // `owner_referents` covers them alike.
        let (held, held_referent) = unsafe {
            (
                *self.owner_types.get_unchecked(owner.index()),
                *self.owner_referents.get_unchecked(owner.index()),
            )
        };
        if held == SlotType::Tagged {
            return false;
        }
        let class = held.join(incoming());
        let joined = held_referent.join(referent);
        (class != held || joined != held_referent) && self.widen_owner(owner, class, joined)
    }

    /// `get_unchecked` of a vector outside dictionary mode; `None` for a dictionary, whose
    /// out-of-line read a caller may leave to its slower path to keep its own code call-free.
    ///
    /// # Safety
    /// As for `get_unchecked`.
    #[inline(always)]
    pub(crate) unsafe fn get_shaped(&self, vector: ValueVec, index: usize) -> Option<Value> {
        debug_assert!(!vector.has_inline_property_storage());
        if vector.is_dictionary() {
            return None;
        }
        debug_assert!(index < self.len(vector));
        if vector.is_narrow() {
            // SAFETY: as for `get_unchecked`.
            return Some(unsafe { self.narrow_get(vector, index) });
        }
        // SAFETY: as for `get_unchecked`.
        Some(unsafe { self.get_flat_at(vector.start(), index) })
    }

    /// Records that narrow `vector` widens for a value without a narrow form: its shape's
    /// objects keep ordinary runs from then on (`widened_shapes`). A structural widen (an
    /// added property, extras) says nothing of the shape's values and leaves it narrowable.
    pub(crate) fn keep_shape_wide(&mut self, vector: ValueVec) {
        self.widened_shapes
            .insert_growing(vector.shape().index());
    }

    /// `widen` for a value without a narrow form (`keep_shape_wide`).
    pub(crate) fn widen_for_value(&mut self, vector: ValueVec) -> ValueVec {
        self.keep_shape_wide(vector);
        self.widen(vector)
    }

    /// `vector`, a narrow vector, widened in place of its owner: an ordinary run holding its
    /// values decoded (`run_of`), or a dictionary once the arena's positions are spent; its
    /// narrow run is released. The owner stores the result (`Object::set_properties`).
    pub(crate) fn widen(&mut self, vector: ValueVec) -> ValueVec {
        debug_assert!(vector.is_narrow() && !self.holds_young_run(vector));
        let values = self.narrow_values(vector);
        self.release_held(vector);
        let mut wide = ValueVec {
            start: vector.start & !START_MASK | EMPTY_START,
            auxiliary: vector.auxiliary & !NARROW_FORM,
        };
        if values.is_empty() {
            return wide;
        }
        match self.run_of(&values) {
            Some(start) => wide.start = start | (wide.start & !START_MASK),
            None => wide.use_dictionary(self.allocate_dictionary(values)),
        }
        wide
    }
}
