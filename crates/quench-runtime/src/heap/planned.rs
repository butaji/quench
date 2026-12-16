use super::*;
use crate::typed_ir::Referent;
use quench_edge::ShapeId;

/// The inline slots of a planned object: its first `len` values, `undefined` past them.
#[inline]
fn inline_slots(values: &[Value], len: usize) -> [Value; INLINE_PROPERTY_COUNT] {
    // A fixed-length select per slot: a copy of `len` values was a `memcpy` call,
    // which gave every planned construct a frame.
    std::array::from_fn(|slot| {
        if slot < len {
            values.get(slot).copied().unwrap_or(Value::UNDEFINED)
        } else {
            Value::UNDEFINED
        }
    })
}

impl Heap {
    /// `alloc_object_from_header` of a planned object whose `prototype` is already flagged
    /// (the plan holds only while the prototype layout does) and whose first `len` of `values`
    /// the one owner-chain join admits (`ValueArena::note_plan_values`): no prototype scan, no
    /// per-slot shape lookup.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_planned_object<const N: usize>(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        values: &[Value; N],
        len: usize,
    ) -> Value {
        debug_assert!(self.prototype_flagged(prototype));
        let referents = self.stored_referents(header.shape(), &values[..len]);
        self.properties
            .note_plan_values(header.shape(), &values[..len], &referents);
        let object = if len <= INLINE_PROPERTY_COUNT {
            Object::from_inline_header(header, inline_slots(values, len))
        } else {
            self.properties
                .young_run_padded(values, len)
                .map(|start| Object::from_run_header(header, start))
        };
        match object {
            Some(object) => self.insert_planned_object(object),
            None => self.alloc_planned_slow(prototype, header, values, len),
        }
    }

    /// Stores a planned `object` in a claimed direct object record, or inserts it.
    #[inline]
    fn insert_planned_object(&mut self, object: Object) -> Value {
        match self.claim_object_record() {
            // SAFETY: the claimed record is uninitialized and written whole, before any safepoint.
            Some((value, record)) => {
                unsafe { record.write(object) };
                value
            }
            None => self.insert_object_record(object),
        }
    }

    /// `alloc_planned_object` where its values fit neither the inline slots nor a young run:
    /// the object is built with its properties out of line.
    #[cold]
    #[inline(never)]
    fn alloc_planned_slow(
        &mut self,
        prototype: Value,
        header: InlineObjectHeader,
        values: &[Value],
        len: usize,
    ) -> Value {
        self.alloc_object_with_properties(prototype, header.shape(), &values[..len])
    }

    /// `alloc_planned_object` of a receiver whose `len` fields fit its inline slots, passed as
    /// those slots themselves (`undefined` past `len`): no gathered values array.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_planned_inline(
        &mut self,
        header: InlineObjectHeader,
        prototype: Value,
        inline: [Value; INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Value {
        debug_assert!(self.prototype_flagged(prototype) && len <= INLINE_PROPERTY_COUNT);
        let referents = self.stored_referents(header.shape(), &inline[..len]);
        self.properties
            .note_plan_values(header.shape(), &inline[..len], &referents);
        let Some(object) = Object::from_inline_header(header, inline) else {
            return self.alloc_object_with_properties(prototype, header.shape(), &inline[..len]);
        };
        self.insert_planned_object(object)
    }

    /// The referents of the inline values `inline` in the slots of `shape` (`stored_referent_at`),
    /// all `Unseen` where the arena does not track: no object is read for an untracked arena.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn inline_referents(
        &self,
        shape: ShapeId,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> [Referent; INLINE_PROPERTY_COUNT] {
        let tracked = self.properties.tracks();
        std::array::from_fn(|slot| {
            if tracked {
                self.stored_referent_at(shape, slot, inline[slot])
            } else {
                Referent::Unseen
            }
        })
    }

    /// `alloc_planned_inline` where it calls nothing out of line: `None`, before any effect,
    /// where a value widens its slot's type, has no narrow form, or the record space needs its
    /// slow path, so a handler's hit path builds no frame.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn alloc_planned_inline_quick(
        &mut self,
        header: InlineObjectHeader,
        inline: [Value; INLINE_PROPERTY_COUNT],
        len: usize,
    ) -> Option<Value> {
        let referents = self.inline_referents(header.shape(), inline);
        if !self
            .properties
            .inline_plan_values_admitted(header.shape(), inline, referents, len)
        {
            return None;
        }
        let object = Object::from_inline_header(header, inline)?;
        // The cursor's next id is the call-free case; a spent cursor takes the per-id claim.
        let id = match self.object_records.cursor_take() {
            Some(id) => id,
            None => {
                let id = self.object_records.claim_uninit_quick()?;
                self.allocated += 1;
                id
            }
        };
        // SAFETY: the claimed record is uninitialized and written whole, before any safepoint.
        unsafe { self.object_records.record_ptr(id).write(object) };
        Some(Value::direct_object(id))
    }

    /// A fresh direct object record claimed with nothing written: its `Value` and the address
    /// to write an `Object` at, `None` where the record space needs its slow path (the caller
    /// then allocates as `alloc_planned_object` does). Allocation never collects, so the
    /// address stays valid until the next safepoint; the caller must write the whole record,
    /// and admit its values (`ValueArena::note_plan_values`), before then.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn claim_object_record(&mut self) -> Option<(Value, *mut Object)> {
        let id = self.object_records.bump_id(&mut self.allocated)?;
        Some((Value::direct_object(id), self.object_records.record_ptr(id)))
    }

    /// Gives `object`, a constructor's receiver that no code has seen, allocated from a template
    /// of layout `template` (no properties, inline storage, no extras: `Vm::reserve_learned_receiver`
    /// derives it so), the header `header` of the same prototype and shape over arena storage,
    /// an empty young run reserved for the `slots` values its constructor's receivers reached
    /// (`ValueArena::young_reserved_run`). The receiver's shape, prototype and properties are as
    /// before; only where its values will go changes, so the adds its construction makes append
    /// in place, from the first, up to `slots` (`record_property_append_reserved`), where the
    /// inline slots and each length's class would move them. `false` changes nothing: a
    /// receiver of another layout, or a nursery without the room.
    pub(crate) fn reserve_receiver_run(
        &mut self,
        object: Value,
        template: quench_edge::LayoutId,
        header: InlineObjectHeader,
        slots: usize,
    ) -> bool {
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        self.rewrite_receiver_run(record_id, template, header, slots)
    }

    /// A constructor's receiver born over an empty young run reserved for `slots` values, of
    /// `header` (`InlineObjectHeader::of_run`) under a prototype already flagged as one: the
    /// record `reserve_receiver_run` rewrites, written once. `None`, allocating nothing, where
    /// the nursery has no room.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_reserved_receiver(
        &mut self,
        header: InlineObjectHeader,
        slots: usize,
    ) -> Option<Value> {
        let start = self.properties.young_reserved_run(slots)?;
        let object = Object::from_run_header(header, start);
        debug_assert!(self.prototype_flagged(object.proto()));
        Some(self.insert_object_record(object))
    }

    /// Rewrites direct object record `record_id` over a young run of `slots` values, if it has
    /// the `template` layout and the nursery has the room (`reserve_receiver_run`).
    fn rewrite_receiver_run(
        &mut self,
        record_id: u32,
        template: quench_edge::LayoutId,
        header: InlineObjectHeader,
        slots: usize,
    ) -> bool {
        let Self {
            object_records,
            properties,
            ..
        } = &mut *self;
        // SAFETY: direct-object Values name live records; nothing is stored, so the barrier
        // logs nothing.
        let data = unsafe { object_records.get_live_mut_unbarriered(record_id) };
        if data.layout_id() != template {
            return false;
        }
        let Some(start) = properties.young_reserved_run(slots) else {
            return false;
        };
        // The template's inline storage holds no values and it has no extras, so nothing is
        // lost: the record is rewritten whole, as a planned allocation writes it.
        *data = Object::from_run_header(header, start);
        true
    }

    /// Whether object record `record_id`, which admits a cached add, keeps its values in the run
    /// reserved for it with room for one at `slot` (`Object::admits_reserved_append`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn record_admits_reserved_append(&self, record_id: u32, slot: usize) -> bool {
        self.object_record_by_id(record_id)
            .admits_reserved_append(&self.properties, slot)
    }

    /// The cached add of `value` at `slot` to object record `record_id`, moving to `shape`, into
    /// the run reserved for it (`reserve_receiver_run`, `Object::admits_reserved_append`): the
    /// store alone, where `record_property_append_plain` would find no room. A store the write
    /// barrier would log, or a record without the reservation's room, is left to the caller
    /// (`false`, nothing changed).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn record_property_append_reserved(
        &mut self,
        record_id: u32,
        slot: usize,
        value: Value,
        shape: ShapeId,
    ) -> bool {
        let referent = self.stored_referent_at(shape, slot, value);
        self.append_unlogged(record_id, value, |data, properties, extras| {
            let admitted = data.admits_reserved_append(properties, slot);
            if admitted {
                data.append_reserved(properties, extras, slot, value, shape, referent);
            }
            admitted
        })
    }

    /// `alloc_object` of a fresh object of `prototype` with no properties (`Object::new`),
    /// which admits no slot values: the prototype as given, not decoded back from the layout.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn alloc_empty_object(&mut self, prototype: Value) -> Value {
        let object = Object::new(prototype);
        debug_assert!(
            object.exact_shape() == object.shape()
                && self.properties.shape_length(object.exact_shape()) == 0
        );
        self.mark_prototype(prototype);
        self.insert_object_record(object)
    }
}
