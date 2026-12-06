//! Holder, string and number hints: operands, hit tests and the steps that hold them.

use super::*;

impl Vm {
    /// The data field of a direct object, or of its immediate prototype held in an object
    /// record, among the site's megamorphic entries, which include the primary entry:
    /// `cached_field_hit` and its holder tier for a site past one shape.
    #[inline(always)]
    pub fn polymorphic_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        self.polymorphic_field_entries_hit::<true>(p, object, site, EMPTY_CACHE)
            .map(|(value, _)| value)
    }

    /// The value prototype-held hint `index` (`hold_holder_hint`) holds for a read of `atom`
    /// from the direct object or array `object`: a receiver of its shape and prototype reads it
    /// again while the hint's watch holds, whose prototype, marked, has changed neither layout
    /// nor values since. `None` for any other receiver or name, a retired watch, or no such
    /// hint.
    #[inline(always)]
    pub fn holder_hint_hit(&self, index: u16, atom: Atom, object: Value) -> Option<Value> {
        self.holder_hint_hit_in(index, atom, self.hinted_receiver(object)?)
    }

    /// The operands of prototype hint `index` for a read of `atom` (`IcOp::Held`): its guard
    /// word, its watch's address and its value's bits; `None` where no hint of that atom is held.
    /// The watch lives as long as the hint, which outlives the read it is given to.
    #[inline(always)]
    pub fn holder_hint_operands(&self, index: u16, atom: Atom) -> Option<(u64, u64, u64)> {
        let hint = self
            .field_state
            .holder_hints
            .holder
            .get(usize::from(index))?;
        (hint.atom == atom).then(|| {
            (
                hint.guard,
                std::rc::Rc::as_ptr(&hint.watch) as u64,
                hint.value.to_bits(),
            )
        })
    }

    /// `holder_hint_hit` of the object part `receiver` (`hinted_receiver`).
    #[inline(always)]
    pub(in crate::vm) fn holder_hint_hit_in(
        &self,
        index: u16,
        atom: Atom,
        receiver: &crate::heap::Object,
    ) -> Option<Value> {
        let hint = self
            .field_state
            .holder_hints
            .holder
            .get(usize::from(index))?;
        // SAFETY: the hint's watch is live as long as the hint.
        (hint.atom == atom).then(|| unsafe {
            crate::staged::holder::concrete_holder_read(
                receiver,
                hint.guard,
                std::rc::Rc::as_ptr(&hint.watch),
                hint.value,
            )
        })?
    }

    /// `holder_hint_hit` over the up to four prototype hints `arms` names, sixteen bits each,
    /// an index plus one (zero for none): a polymorphic read whose receivers' prototypes each hold
    /// the name (`polymorphic_entry`). The receiver's object part is resolved once.
    #[inline(always)]
    pub fn holder_arms_hit(&self, arms: u64, atom: Atom, object: Value) -> Option<Value> {
        if arms == 0 {
            return None;
        }
        let receiver = self.hinted_receiver(object)?;
        let mut rest = arms;
        while rest != 0 {
            let arm = rest as u16;
            if arm != 0
                && let Some(value) = self.holder_hint_hit_in(arm - 1, atom, receiver)
            {
                return Some(value);
            }
            rest >>= u16::BITS;
        }
        None
    }

    /// Whether the holder hint `index` is held and its watch still published.
    #[inline(always)]
    pub fn holder_hint_live(&self, index: u16) -> bool {
        self.field_state
            .holder_hints
            .holder
            .get(usize::from(index))
            .is_some_and(|hint| hint.watch.is_published())
    }

    /// The operands of string hint `index` for a read of `atom` (`IcOp::HeldString`): its watch's
    /// address and its value's bits; `None` where no `String.prototype` hint of that atom is held.
    #[inline(always)]
    pub fn string_hint_operands(&self, index: u16, atom: Atom) -> Option<(u64, u64)> {
        let hint = self
            .field_state
            .holder_hints
            .holder
            .get(usize::from(index))?;
        (hint.atom == atom && hint.holder == self.prototypes.string_proto).then(|| {
            (
                std::rc::Rc::as_ptr(&hint.watch) as u64,
                hint.value.to_bits(),
            )
        })
    }

    /// The operands of number hint `index` for a read of `atom` (`IcOp::HeldNumber`): its watch's
    /// address and its value's bits; `None` where no `Number.prototype` hint of that atom is held.
    #[inline(always)]
    pub fn number_hint_operands(&self, index: u16, atom: Atom) -> Option<(u64, u64)> {
        let hint = self
            .field_state
            .holder_hints
            .holder
            .get(usize::from(index))?;
        (hint.atom == atom && hint.holder == self.prototypes.number_proto).then(|| {
            (
                std::rc::Rc::as_ptr(&hint.watch) as u64,
                hint.value.to_bits(),
            )
        })
    }

    /// The object part of a direct object, array, function or ordinary builtin, whose own
    /// shape and prototype link a prototype-held hint tests (`holder_hint_hit`).
    #[inline(always)]
    fn hinted_receiver(&self, object: Value) -> Option<&crate::heap::Object> {
        if let Some(record_id) = object.direct_object_index() {
            return Some(self.core.heap.object_record_by_id(record_id));
        }
        self.core.heap.held_other_receiver(object)
    }

    /// The layout id (`Object::hint_shape`) of any receiver with an object part a hint reads
    /// (`hinted_receiver`): a direct object or array, a function, a collection, DataView or
    /// buffer. A generated read row guards it with `IcOp::GuardLayout`, one compare that
    /// proves the shape, form and prototype link of a function's or cell's record too.
    pub(in crate::vm) fn receiver_layout_hint(&self, object: Value) -> Option<u32> {
        self.hinted_receiver(object)
            .map(crate::heap::Object::hint_shape)
    }

    /// Makes `value`, which the immediate prototype of the direct object or array `object`
    /// answered for a read of `atom`, a record's hint (`hold_prototype_hint`); `None` for
    /// another receiver.
    pub fn hold_holder_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        object: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        let receiver = self.hinted_receiver(object)?;
        // Both header words, storage form and prototype link included, which `holder_read`
        // compares.
        let (guard, prototype) = (receiver.guard_word(), receiver.proto());
        self.hold_prototype_hint(owned, atom, guard, prototype, value, limit)
    }

    /// Makes `value`, which `String.prototype` answered for a string primitive's read of
    /// `atom`, a record's hint (`hold_prototype_hint`).
    pub fn hold_string_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        // No object's auxiliary word is `NO_FIELD_RECEIVER`, so no object matches the guard.
        self.hold_prototype_hint(
            owned,
            atom,
            u64::from(NO_FIELD_RECEIVER) << u32::BITS,
            self.prototypes.string_proto,
            value,
            limit,
        )
    }

    /// Makes `value`, which `Number.prototype` answered for a number primitive's read of `atom`, a
    /// record's hint (`hold_prototype_hint`).
    pub fn hold_number_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        // As `hold_string_hint`: no object's auxiliary word is `NO_FIELD_RECEIVER`.
        self.hold_prototype_hint(
            owned,
            atom,
            u64::from(NO_FIELD_RECEIVER) << u32::BITS,
            self.prototypes.number_proto,
            value,
            limit,
        )
    }

    /// Makes `value`, which `prototype` answered for a read of `atom` from a receiver of
    /// exact shape `receiver`, a record's hint: in place of `owned`, the hint the record
    /// holds, else as a new one; its index, `None` once the indices reach `limit`. The
    /// prototype is marked first, so a change to its values retires the hint's watch.
    fn hold_prototype_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        guard: u64,
        prototype: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        self.core.heap.mark_prototype(prototype);
        let watch =
            crate::heap::watch_prototype_values(self.core.heap.object(prototype)?.exact_shape())?;
        let hint = super::super::holder_hints::HolderHint {
            guard,
            atom,
            holder: prototype,
            value,
            watch,
        };
        if let Some(index) =
            owned.filter(|&index| usize::from(index) < self.field_state.holder_hints.holder.len())
        {
            self.field_state.holder_hints.holder[usize::from(index)] = hint;
            return Some(index);
        }
        let index = u16::try_from(self.field_state.holder_hints.holder.len())
            .ok()
            .filter(|&index| index < limit)?;
        self.field_state.holder_hints.holder.push(hint);
        Some(index)
    }

    /// `polymorphic_field_hit` with which entry answered, whose own one a lane record keeps as
    /// its hint (`LaneInstruction::field_hint`).
    #[inline(always)]
    pub(in crate::vm) fn polymorphic_field_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<(Value, PolymorphicHit)> {
        self.polymorphic_field_entries_hit::<true>(p, object, site, EMPTY_CACHE)
    }

    /// `polymorphic_field_hit` among the inline entries alone: `None` for a site whose
    /// entries moved to the hash, which the general cached read (`probed_field_miss_value`)
    /// answers. Its probe keeps few values live, so a lane handler inlining it saves no
    /// registers.
    #[inline(always)]
    pub fn inline_polymorphic_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        self.polymorphic_field_entries_hit::<false>(p, object, site, EMPTY_CACHE)
            .map(|(value, _)| value)
    }

    /// `inline_polymorphic_field_hit` that tests `hint`, an own entry of the site a lane
    /// record keeps (`LaneInstruction::field_hint`), before the site's entries; with which
    /// entry answered.
    #[inline(always)]
    pub fn hinted_polymorphic_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
        hint: FieldCache,
    ) -> Option<(Value, PolymorphicHit)> {
        self.polymorphic_field_entries_hit::<false>(p, object, site, hint)
    }
}
