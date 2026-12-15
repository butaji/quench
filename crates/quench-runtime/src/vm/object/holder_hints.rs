//! Holder, string and number hints: operands, hit tests and the steps that hold them.

use super::*;
use crate::heap::ProtoLink;
use crate::vm::cache_dependents::{HeldCache, hold_values};
use crate::vm::holder_hints::{HolderHint, read_hint};
use crate::vm::{FieldKey, Rests};
use quench_edge::{LayoutId, ShapeId};

/// Each field of the record's mode holds a one-based hint index. Empty arms
/// remain available for insertion, and a retired arm can reuse its allocation.
#[inline]
fn holder_arms(mode: u64) -> impl Iterator<Item = (u32, Option<u16>)> {
    (0..u64::BITS / u16::BITS).map(move |slot| {
        let shift = slot * u16::BITS;
        (shift, ((mode >> shift) as u16).checked_sub(1))
    })
}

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

    /// Resolve the receiver once for the primary hint and all alternative prototypes.
    /// Each candidate still requires the staged layout proof and a live hint cell.
    #[inline]
    pub fn holder_hint_hit(
        &self,
        primary: Option<u16>,
        mode: u64,
        atom: Atom,
        object: Value,
    ) -> Option<Value> {
        if primary.is_none() && mode == 0 {
            return None;
        }
        let receiver = self.hinted_receiver(object)?;
        let read = |index| self.holder_hint_hit_in(index, atom, receiver);
        primary
            .and_then(read)
            .or_else(|| holder_arms(mode).find_map(|(_, arm)| arm.and_then(read)))
    }

    /// The `Rests` of a prototype-held read of `object` (`hold_holder_hint`, `bake_arm`): the holder is its prototype,
    /// one link above it, and the fact holds the holder's values and layout.
    pub fn holder_rests(&mut self, object: Value) -> Option<Rests> {
        let receiver = self.hinted_receiver(object)?;
        let prototype = receiver.proto();
        let shape = self.heap.object(prototype)?.exact_shape();
        self.rests_of(FieldKey::holder(shape, ProtoLink::of(prototype), 1))
    }

    /// The `Rests` of a primitive's read held by `holder` (`hold_primitive_hint`): the holder's values, no chain.
    pub fn primitive_rests(&mut self, holder: Value) -> Option<Rests> {
        let shape = self.heap.object(holder)?.exact_shape();
        self.rests_of(FieldKey::holder(shape, ProtoLink::of(holder), 0))
    }

    /// The receiver layout (`receiver_layout_hint`) and the exact shape of the immediate prototype of `object`, which a
    /// baked polymorphic arm rests on: the prototype is marked first, so a change to its values retires the arm's record.
    pub fn arm_holder(&mut self, object: Value) -> Option<(LayoutId, ShapeId)> {
        let receiver = self.hinted_receiver(object)?;
        let (layout, prototype) = (receiver.hint_layout(), receiver.proto());
        self.heap.mark_prototype(prototype);
        let shape = self.heap.object(prototype)?.exact_shape();
        Some((layout, shape))
    }

    /// The operands of prototype hint `index` for a read of `atom` (`IcOp::Held`): its guard
    /// word and its value's bits; `None` where no hint of that atom is held. A retired hint
    /// has its value cleared, so the read needs no validity flag.
    #[inline(always)]
    pub fn holder_hint_operands(&self, index: u16, atom: Atom) -> Option<(u64, u64)> {
        read_hint(&self.field.holder_hints.holder, index, |hint| {
            (hint.atom == atom).then(|| (hint.guard, hint.value.to_bits()))
        })
    }

    /// `holder_hint_hit` of the object part `receiver` (`hinted_receiver`).
    #[inline(always)]
    fn holder_hint_hit_in(
        &self,
        index: u16,
        atom: Atom,
        receiver: &crate::heap::Object,
    ) -> Option<Value> {
        read_hint(&self.field.holder_hints.holder, index, |hint| {
            (hint.atom == atom)
                .then(|| crate::staged::holder::concrete_holder_read(receiver, hint.guard, hint.value))
                .flatten()
        })
    }

    /// Keep the primary hint while it is live. Update only the first free or
    /// invalidated arm, leaving the record unchanged on exhaustion.
    pub fn hold_holder_arm(
        &mut self,
        mode: u64,
        atom: Atom,
        object: Value,
        value: Value,
    ) -> Option<u64> {
        let (shift, owned) = holder_arms(mode)
            .find(|(_, arm)| arm.is_none_or(|index| !self.holder_hint_live(index)))?;
        let index = self.hold_holder_hint(owned, atom, object, value, u16::MAX - 1)?;
        let mask = u64::from(u16::MAX) << shift;
        Some((mode & !mask) | (u64::from(index + 1) << shift))
    }

    /// Whether the holder hint `index` is still held (its cell has not been emptied).
    #[inline]
    pub fn holder_hint_live(&self, index: u16) -> bool {
        self.field
            .holder_hints
            .holder
            .get(usize::from(index))
            .is_some_and(|hint| hint.is_held())
    }

    /// The operand of string hint `index` for a read of `atom` (`IcOp::HeldString`): its value's
    /// bits; `None` where no `String.prototype` hint of that atom is held.
    #[inline(always)]
    pub fn string_hint_operands(&self, index: u16, atom: Atom) -> Option<u64> {
        read_hint(&self.field.holder_hints.holder, index, |hint| {
            (hint.holder == self.proto.string && hint.atom == atom).then(|| hint.value.to_bits())
        })
    }

    /// The operand of number hint `index` for a read of `atom` (`IcOp::HeldNumber`): its value's
    /// bits; `None` where no `Number.prototype` hint of that atom is held.
    #[inline(always)]
    pub fn number_hint_operands(&self, index: u16, atom: Atom) -> Option<u64> {
        read_hint(&self.field.holder_hints.holder, index, |hint| {
            (hint.holder == self.proto.number && hint.atom == atom).then(|| hint.value.to_bits())
        })
    }

    /// The object part of a direct object, array, function or ordinary builtin, whose own
    /// shape and prototype link a prototype-held hint tests (`holder_hint_hit`).
    #[inline(always)]
    fn hinted_receiver(&self, object: Value) -> Option<&crate::heap::Object> {
        let data = if let Some(record_id) = object.direct_object_index() {
            Some(self.heap.object_record_by_id(record_id))
        } else {
            self.heap.held_other_receiver(object)
        }?;
        (!(self.proto_mutated_after_nil() && self.has_metatable(data))).then_some(data)
    }

    /// The layout id (`Object::hint_layout`) of any receiver with an object part a hint reads
    /// (`hinted_receiver`): a direct object or array, a function, a collection, DataView or
    /// buffer. A generated read row guards it with `IcOp::GuardLayout`, one compare that
    /// proves the shape, form and prototype link of a function's or cell's record too.
    pub fn receiver_layout_hint(&self, object: Value) -> Option<LayoutId> {
        self.hinted_receiver(object)
            .map(crate::heap::Object::hint_layout)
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

    /// Makes `value`, which `holder` (`String.prototype` or `Number.prototype`) answered for a
    /// primitive's read of `atom`, a record's hint (`hold_prototype_hint`): the receiver is any
    /// primitive of the kind, so no object's guard matches it.
    pub fn hold_primitive_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        holder: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        self.hold_prototype_hint(
            owned,
            atom,
            u64::from(NO_FIELD_RECEIVER) << u32::BITS,
            holder,
            value,
            limit,
        )
    }

    /// Makes `value`, which `prototype` answered for a read of `atom` from a receiver of
    /// exact shape `receiver`, a record's hint: in place of `owned`, the hint the record
    /// holds, else as a new one; its index, `None` once the indices reach `limit`. The
    /// prototype is marked first, so a change to its values empties the hint's cell.
    fn hold_prototype_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        guard: u64,
        prototype: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        self.heap.mark_prototype(prototype);
        let shape = self.heap.object(prototype)?.exact_shape();
        let hint = HolderHint {
            guard,
            atom,
            holder: prototype,
            value,
            shape,
        };
        let held = HeldCache::hold(hint, |dependent| hold_values(dependent, shape))?;
        if let Some(index) =
            owned.filter(|&index| usize::from(index) < self.field.holder_hints.holder.len())
        {
            self.field.holder_hints.holder[usize::from(index)] = held;
            return Some(index);
        }
        let index = u16::try_from(self.field.holder_hints.holder.len())
            .ok()
            .filter(|&index| index < limit)?;
        self.field.holder_hints.holder.push(held);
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
