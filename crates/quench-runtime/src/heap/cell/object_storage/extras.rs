//! The object's extras record and rare extras: installed on first change, and the payload word moved into them.

use super::*;

impl Object {

    /// Whether the object owns extras (`ExtrasRecord`): the data a plain object lacks.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn has_extras(&self) -> bool {
        self.extras_id().is_some()
    }

    /// The object's extras record, where it has one.
    #[inline]
    pub(crate) fn extras<'a>(&self, arena: &'a impl ExtrasRead) -> Option<&'a ExtrasRecord> {
        self.extras_id().map(|id| arena.record(id))
    }

    /// The object's extras record for a change, installed on first use.
    pub(crate) fn extras_mut<'a>(
        &mut self,
        arena: &'a mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> &'a mut ExtrasRecord {
        let id = match self.extras_id() {
            Some(id) => id,
            None => self.install_extras(arena, elements),
        };
        arena.record_mut(id)
    }

    /// The object's extras record for a change, where it has one.
    #[inline]
    pub(crate) fn extras_mut_existing<'a>(
        &mut self,
        arena: &'a mut ExtrasArena,
    ) -> Option<&'a mut ExtrasRecord> {
        self.extras_id().map(|id| arena.record_mut(id))
    }

    /// The object's rare extras, where it has any.
    #[inline]
    pub(crate) fn rare<'a>(&self, arena: &'a impl ExtrasRead) -> Option<&'a RareExtras> {
        self.extras_id().and_then(|id| arena.rare(id))
    }

    /// The object's rare extras for a change, made empty on first use.
    pub(crate) fn rare_mut<'a>(
        &mut self,
        arena: &'a mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> &'a mut RareExtras {
        let id = match self.extras_id() {
            Some(id) => id,
            None => self.install_extras(arena, elements),
        };
        arena.rare_mut(id)
    }

    /// The object's rare extras for a change, where it has any.
    #[inline]
    pub(crate) fn rare_existing_mut<'a>(
        &mut self,
        arena: &'a mut ExtrasArena,
    ) -> Option<&'a mut RareExtras> {
        self.extras_id().and_then(|id| arena.rare_existing_mut(id))
    }

    /// Moves the payload word into a new extras record, which the object then owns, and returns
    /// its id.
    pub(super) fn install_extras(
        &mut self,
        arena: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> ArenaId<ExtrasRecord> {
        // Inline-elements arrays pack elements inside `payload`; materialize before taking extras.
        self.materialize_inline_array_elements(elements);
        // Extras hold a wide run's start only: a narrow run's owner widens first
        // (`access::widen_narrow_run`).
        assert!(
            !self.holds_narrow_run(),
            "a narrow run widens before its owner takes extras"
        );
        let (inline, arena_start) = self.payload_inline_and_position();
        let elements = self.payload_backing().run().raw();
        let id = arena.alloc().expect("the object extras arena's range");
        *arena.record_mut(id) = ExtrasRecord {
            inline_properties: inline,
            arena_start,
            elements,
            element_facts: 0,
            pad: Default::default(),
            rare: NO_PART,
        };
        self.payload = Self::tag_extras(id);
        // Extras are never dropped while the object lives, so the bit only sets.
        self.note_shape_layout_change();
        self.set_aux(self.aux() | crate::value_vec::EXTRAS_FORM);
        id
    }

    /// The inline values and arena start the payload word moves into extras with: the inline
    /// values of an inline-storage object, or else its storage position.
    pub(super) fn payload_inline_and_position(&self) -> ([Value; INLINE_PROPERTY_COUNT], u32) {
        if self.meta() & OBJECT_INLINE_STORAGE != 0 {
            (Self::unpack_inline(self.payload), 0)
        } else {
            (
                [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
                self.payload_position(),
            )
        }
    }

    /// The backing an array's payload word holds, which moves into extras with it; an object that
    /// is no array takes an empty backing.
    pub(super) fn payload_backing(&self) -> super::super::ArrayElements {
        if self.meta() & OBJECT_ARRAY != 0 {
            super::super::ArrayElements::from_raw(self.payload)
        } else {
            super::super::ArrayElements::new()
        }
    }

}
