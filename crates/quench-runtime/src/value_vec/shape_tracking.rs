//! Value arena storage: shape tracking.

use super::*;

impl ValueArena {
    pub(crate) fn register_shape(&mut self, shape: u32, length: usize) {
        if self.shape_readers.retire(shape) {
            fact_stats::retired(FactKind::Shape, u64::from(shape));
        }
        assert!(shape < SHAPE_LIMIT, "object shape table exhausted");
        assert!(
            length <= u32::MAX as usize,
            "object has too many properties"
        );
        let shape = shape as usize;
        if self.shape_lengths.len() <= shape {
            self.shape_lengths.resize(shape + 1, 0);
        }
        self.shape_lengths[shape] = length as u32;
    }

    pub(crate) fn reset_shapes(&mut self) {
        self.widened_shapes.clear();
        self.shape_readers.reset();
        self.slot_readers.reset();
        self.tracking = false;
        self.float = false;
        self.widened.clear();
        self.shape_lengths.clear();
        self.shape_lengths.push(0);
        self.shape_chains.clear();
        self.chain_owners.clear();
        self.owner_types.clear();
        self.owner_epoch += 1;
    }

    /// Registers `shape`, of `length` slots, made from `parent` (of `parent_length`): one slot
    /// longer extends the parent's chain, owning the new slot, sharing the chain where the
    /// parent's is its end; as long shares it; anything else owns every slot itself.
    pub(crate) fn register_derived_shape(
        &mut self,
        shape: u32,
        length: usize,
        parent: Option<(u32, usize)>,
    ) {
        self.register_shape(shape, length);
        // Owners serve only kept representations; tracking's start registers every shape.
        if !self.tracking {
            return;
        }
        let index = shape as usize;
        if self.shape_chains.len() <= index {
            self.shape_chains.resize(index + 1, 0);
            self.owner_types.resize(index + 1, SlotType::None);
        }
        if self.slot_readers.retire(shape) {
            fact_stats::retired(FactKind::Slot, u64::from(shape));
        }
        self.owner_types[index] = SlotType::None;
        self.owner_epoch += 1;
        let chain = self.append_owner_chain(shape, length, parent);
        self.shape_chains[index] = u32::try_from(chain).expect("slot owner chains fit u32");
    }

    /// The start in `chain_owners` of `shape`'s owner chain of `length` slots, appended past the
    /// existing chains unless its parent's chain covers all but its last slot (then shared).
    fn append_owner_chain(
        &mut self,
        shape: u32,
        length: usize,
        parent: Option<(u32, usize)>,
    ) -> usize {
        // A parent's chain covers its length once registered; one that does not (a parent the
        // heap never registered at that length) lends no owners, and the child owns its slots.
        let covered = parent.filter(|(parent, parent_length)| {
            self.shape_chains
                .get(*parent as usize)
                .is_some_and(|base| *base as usize + parent_length <= self.chain_owners.len())
        });
        match covered {
            Some((parent, parent_length)) if length == parent_length => {
                self.shape_chains[parent as usize] as usize
            }
            Some((parent, parent_length)) if length == parent_length + 1 => {
                let base = self.shape_chains[parent as usize] as usize;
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

    /// Observes a write of `value` to `slot` of an object of `shape`, where the
    /// shape holds the slot (an ordinary shape's; a dictionary's holds none of its own).
    #[inline(always)]
    pub(crate) fn note_shape_value(&mut self, shape: u32, slot: usize, value: Value) {
        if self.tracking && slot < self.shape_length(shape) && !value.is_deleted() {
            self.note_slot_value(shape, slot, value);
        }
    }

    /// Observes an object's initial values, slot by slot.
    pub(crate) fn note_shape_values(&mut self, shape: u32, values: &[Value]) {
        if !self.tracking {
            return;
        }
        for (slot, value) in values.iter().copied().enumerate() {
            self.note_shape_value(shape, slot, value);
        }
    }

    /// Starts joining writes' classes from none: the caller joins what live objects hold.
    pub(crate) fn track(&mut self) {
        self.slot_readers.reset();
        self.tracking = true;
        self.float = switches::float_slots();
        self.widened.clear();
        self.owner_types.fill(SlotType::None);
        self.owner_epoch += 1;
    }

    /// Whether slots of Number owners hold raw doubles.
    #[inline(always)]
    pub(crate) fn float_slots(&self) -> bool {
        self.float
    }

    /// The epoch of the owners' types (`owner_epoch`): an `encodings_match` proof holds while it is current.
    #[inline(always)]
    pub(crate) fn owner_epoch(&self) -> u64 {
        self.owner_epoch
    }

    /// Whether the first `len` slots of an object of `source` shape and of `target` shape each have
    /// one encoding (`word_type`), so a word of one shape's slot is the word of the other's. Both
    /// shapes must hold `len` slots; the proof holds under the current `owner_epoch`.
    pub(crate) fn encodings_match(&self, source: u32, target: u32, len: usize) -> bool {
        self.shape_length(source) == len
            && self.shape_length(target) == len
            && (0..len).all(|slot| self.word_type(source, slot) == self.word_type(target, slot))
    }

    /// Whether the word of `slot` of an object of `shape` is a raw double, which only a native reader
    /// that knows its owner's type may read (`Representation::Float64`).
    #[inline(always)]
    pub(crate) fn holds_raw_doubles(&self, shape: u32, slot: usize) -> bool {
        self.word_type(shape, slot).rep() == Representation::Float64
    }

    /// The type whose encoding the word of `slot` of an object of `shape` has (`encode_slot`): its
    /// owner's where Number slots hold doubles, else the type of tagged words. Defined for the
    /// slots of a registered shape; any other slot is tagged.
    #[inline(always)]
    pub(crate) fn word_type(&self, shape: u32, slot: usize) -> SlotType {
        if self.float
            && slot < self.shape_length(shape)
            && (shape as usize) < self.shape_chains.len()
        {
            self.slot_observation(shape, slot)
        } else {
            SlotType::Tagged
        }
    }

    /// Whether writes join their values' classes.
    #[inline]
    pub(crate) fn tracks(&self) -> bool {
        self.tracking
    }

    /// The slots `shape`'s objects store.
    #[inline]
    pub(crate) fn shape_length(&self, shape: u32) -> usize {
        self.shape_lengths
            .get(shape as usize)
            .map_or(0, |length| *length as usize)
    }

    /// The shape that added `slot` of `shape`'s objects, whose representation it shares.
    #[inline(always)]
    pub(crate) fn slot_owner(&self, shape: u32, slot: usize) -> u32 {
        self.chain_owners[self.shape_chains[shape as usize] as usize + slot]
    }

    /// The type every value `slot` of `shape` holds is of, while tracking (`owner_types`).
    #[inline(always)]
    pub(crate) fn slot_observation(&self, shape: u32, slot: usize) -> SlotType {
        self.owner_types[self.slot_owner(shape, slot) as usize]
    }

    /// Observe the next departure from this shape, not the contents of its slots.
    /// The caller must establish its target-shape assumption before subscribing.
    pub(crate) fn subscribe_shape(
        &mut self,
        shape: u32,
        code: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        if shape as usize >= self.shape_lengths.len() {
            return false;
        }
        self.shape_readers.subscribe(shape, code)
    }

    #[inline(always)]
    pub(crate) fn note_shape_transition(&mut self, previous: u32, next: u32) {
        if previous != next && self.shape_readers.retire(previous) {
            fact_stats::retired(FactKind::Shape, u64::from(previous));
        }
    }

    /// Joins `value`'s class into `slot` of `shape`'s representation; whether it widened. Only a
    /// widening is out of line (`widen_owner`): an untracked store is the test alone.
    #[inline(always)]
    pub(crate) fn note_slot_value(&mut self, shape: u32, slot: usize, value: Value) -> bool {
        self.tracking && {
            let owner = self.slot_owner(shape, slot);
            self.join_slot_owner(owner, value)
        }
    }

    #[inline(never)]
    pub(super) fn widen_owner(&mut self, owner: u32, class: SlotType) -> bool {
        self.owner_epoch += 1;
        if self.slot_readers.retire(owner) {
            fact_stats::retired(FactKind::Slot, u64::from(owner));
        }
        let held = std::mem::replace(&mut self.owner_types[owner as usize], class);
        if self.float && (held == SlotType::Number) != (class == SlotType::Number) {
            self.widened.push(owner);
        }
        true
    }

    /// Whether an owner changed the encoding of its words since the heap last recoded them.
    #[inline(always)]
    pub(crate) fn has_widened(&self) -> bool {
        !self.widened.is_empty()
    }

    /// Whether the heap has a store's aftermath to settle (`Heap::settle_arena`): owners to
    /// recode, or grown runs to charge.
    #[inline(always)]
    pub(crate) fn has_notices(&self) -> bool {
        self.grown_values != 0 || self.has_widened()
    }

    /// The values grown runs took since the last call.
    pub(crate) fn take_grown_values(&mut self) -> usize {
        std::mem::take(&mut self.grown_values)
    }

    /// The owners whose words wait for recoding (`recode_owned_run`), sorted, each once.
    pub(crate) fn take_widened(&mut self) -> Vec<u32> {
        let mut owners = std::mem::take(&mut self.widened);
        owners.sort_unstable();
        owners.dedup();
        owners
    }

    /// Recodes the `len` slots of the run at `start`, the values of an object of `shape`, whose
    /// owners are in `owners` (sorted), to the encodings the owners hold now. A word is decoded as
    /// any owner's, then encoded as its own, so a recoding of a word already in its encoding
    /// changes nothing.
    pub(crate) fn recode_owned_run(
        &mut self,
        (start, shape, len): (usize, u32, usize),
        owners: &[u32],
    ) {
        if shape as usize >= self.shape_chains.len() {
            return;
        }
        for slot in 0..len {
            if owners.binary_search(&self.slot_owner(shape, slot)).is_ok() {
                self.recode_word(start + slot, self.word_type(shape, slot));
            }
        }
    }

    /// `recode_owned_run` of every slot, for a run written in the encoding of tagged values
    /// (`with_values`, `young_run_padded`), which the heap recodes once the values are admitted.
    #[inline(always)]
    pub(crate) fn recode_run(&mut self, start: usize, shape: u32, len: usize) {
        if self.float {
            self.recode_run_words(start, shape, len);
        }
    }

    #[inline(never)]
    pub(super) fn recode_run_words(&mut self, start: usize, shape: u32, len: usize) {
        for slot in 0..len {
            self.recode_word(start + slot, self.word_type(shape, slot));
        }
    }

    pub(super) fn recode_word(&mut self, at: usize, ty: SlotType) {
        self.values[at] = encode_slot(ty, decode_slot(SlotType::Number, self.values[at]));
    }

    /// `len` values of the run at `start` as values (`decode_slot`), for storage that holds them so.
    pub(super) fn decoded_run(&self, start: usize, len: usize) -> Vec<Value> {
        self.values[start..start + len]
            .iter()
            .map(|word| decode_slot(read_type(), *word))
            .collect()
    }

    /// Admits the possible writes of a no-reentry raw slot capability before exposing it.
    pub(crate) fn note_slot_type(
        &mut self,
        shape: u32,
        slot: usize,
        ty: crate::typed_ir::Type,
    ) -> bool {
        if !self.tracking {
            return false;
        }
        let owner = self.slot_owner(shape, slot);
        self.join_owner_type(owner, || SlotType::from_type(ty))
    }

    /// Joins `incoming` into the slot type `owner` holds; whether it widened.
    #[inline(always)]
    pub(super) fn join_owner_type(
        &mut self,
        owner: u32,
        incoming: impl FnOnce() -> SlotType,
    ) -> bool {
        debug_assert!((owner as usize) < self.owner_types.len());
        // SAFETY: owners come from `chain_owners`, which only names shapes `owner_types` covers.
        let held = unsafe { *self.owner_types.get_unchecked(owner as usize) };
        if held == SlotType::Tagged {
            return false;
        }
        let class = held.join(incoming());
        class != held && self.widen_owner(owner, class)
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
        self.widened_shapes.insert(vector.auxiliary());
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
