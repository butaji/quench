//! Holder, string and number hints: operands, hit tests and the steps that hold them.

use super::*;
use crate::heap::ProtoLink;
use crate::vm::{FieldKey, Rests};
use quench_edge::{LayoutId, ShapeId};

impl Vm {
    /// The data field of a direct object, or of its immediate prototype held in an object
    /// record, among the site's megamorphic entries, which include the primary entry:
    /// `cached_field_hit` and its holder tier for a site past one shape.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn polymorphic_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        site: u16,
    ) -> Option<Value> {
        self.polymorphic_field_entries_hit::<true>(p, object, site, EMPTY_CACHE)
            .map(|(value, _)| value)
    }

    /// The `Rests` of a prototype-held read of `object` (`try_bake_holder_answer`, `bake_arm`): the holder is its prototype,
    /// one link above it, and the fact holds the holder's values and layout.
    pub fn holder_rests(&mut self, object: Value) -> Option<Rests> {
        let receiver = self.hinted_receiver(object)?;
        let prototype = receiver.proto();
        let shape = self.heap.object(prototype)?.exact_shape();
        self.rests_of(FieldKey::holder(shape, ProtoLink::of(prototype), 1))
    }

    /// The `Rests` of a primitive's read held by `holder` (`try_bake_primitive_answer`): the holder's values, no chain.
    pub fn primitive_rests(&mut self, holder: Value) -> Option<Rests> {
        let shape = self.heap.object(holder)?.exact_shape();
        self.rests_of(FieldKey::holder(shape, ProtoLink::of(holder), 0))
    }

    /// Marks `holder` (`String.prototype` or `Number.prototype`) as a prototype and returns its
    /// exact shape for baking a primitive read hint.
    pub fn primitive_holder_shape(&mut self, holder: Value) -> Option<ShapeId> {
        self.heap.mark_prototype(holder);
        Some(self.heap.object(holder)?.exact_shape())
    }

    /// The receiver layout (`receiver_layout_hint`) and the exact shape of the immediate prototype of `object`, which a
    /// baked polymorphic arm or monomorphic held hint rests on: the prototype is marked first, so a change to its values
    /// retires the hint's record.
    pub fn arm_holder(&mut self, object: Value) -> Option<(LayoutId, ShapeId)> {
        let receiver = self.hinted_receiver(object)?;
        let (layout, prototype) = (receiver.hint_layout(), receiver.proto());
        self.heap.mark_prototype(prototype);
        let shape = self.heap.object(prototype)?.exact_shape();
        Some((layout, shape))
    }

    /// The object part of a direct object, array, function or ordinary builtin, whose own
    /// shape and prototype link a prototype-held hint tests.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn hinted_receiver(&self, object: Value) -> Option<&crate::heap::Object> {
        let data = if let Some(record_id) = object.direct_object_index() {
            Some(self.heap.object_record_by_id(record_id))
        } else {
            self.heap.held_other_receiver(object)
        }?;
        (!self.stale_field_chain(|| Some(data))).then_some(data)
    }

    /// The layout id (`Object::hint_layout`) of any receiver with an object part a hint reads
    /// (`hinted_receiver`): a direct object or array, a function, a collection, DataView or
    /// buffer. A generated read row guards it with `IcOp::GuardLayout`, one compare that
    /// proves the shape, form and prototype link of a function's or cell's record too.
    pub fn receiver_layout_hint(&self, object: Value) -> Option<LayoutId> {
        self.hinted_receiver(object)
            .map(crate::heap::Object::hint_layout)
    }

    /// `polymorphic_field_hit` with which entry answered, whose own one a lane record keeps as
    /// its hint (`LaneInstruction::field_hint`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
