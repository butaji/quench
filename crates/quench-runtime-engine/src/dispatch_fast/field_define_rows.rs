//! Field definition rows: defining fields, private names and property records.

use super::*;

script_handler! {
    /// The miss arm of a `GetField` of a local slot's row (`local_field_handler`): the cached read of
    /// the site's tier of the plain local, which binds the record's own-field hint at the primary
    /// own entry so the row reads it next time. Any other read goes through `row_get_field_miss`,
    /// which may move the record to a fitting handler and makes the general read.
    pub(crate) fn local_field_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let tier = field_site_tier_in_lane(unsafe { vm(cx) }, code, i);
        let object = quench_runtime::bytecode::FieldBase(i.b).local_index().and_then(|slot| plain_local_operand(cx, slot));
        let value = object.and_then(|object| match tier {
            FieldSiteTier::Own => returning_field_hit::<RETURNING_FIELD_OWN>(unsafe { vm(cx) }, code, object, i.c),
            FieldSiteTier::Holder => returning_field_hit::<RETURNING_FIELD_HOLDER>(unsafe { vm(cx) }, code, object, i.c),
            FieldSiteTier::Inherited => returning_field_hit::<RETURNING_FIELD_INHERITED>(unsafe { vm(cx) }, code, object, i.c),
            FieldSiteTier::Nested | FieldSiteTier::General | FieldSiteTier::Getter | FieldSiteTier::Polymorphic => None,
        });
        // An own hit binds the row's hint, which reads it from now on: this read is the row's.
        if let (Some(_), FieldSiteTier::Own, Some(object)) = (value, tier, object) {
            local_fields::bind_local_field_hint(cx, ip, object, i.c);
            resume!(cx, general_step(cx, r, ip, Carried::script(cx)))
        }
        // A read the site's tier does not hold (another shape, an array's length) that runs no guest code.
        let plain = || object.and_then(|object| plain_field_in_lane(unsafe { vm(cx) }, object, i.imm()));
        let Some(value) = value.or_else(plain) else {
            sibling!(row_get_field_miss, r, ip, Carried::script(cx))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script(cx))
    }
}

script_handler! {
    /// A nested `GetField` no generated row reads (`nested_row_site`: its second step is a `length`)
    /// whose steps hit their entries without guest code (`nested_hit_in_lane`), read in place; any
    /// other read takes the general row (`general_step_in_lane`).
    pub(crate) fn get_field_nested_in_place<>(cx, r, ip, i, view) {
        let Some(value) = (unsafe { nested_hit_in_lane(cx, r, ip, i) }) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A nested `GetField` whose steps hit their entries without guest code
    /// (`nested_hit_in_lane`); any other read takes the general row (`general_step_in_lane`). A miss
    /// retires a formed instance to `NESTED_SITE`, and a hit re-chooses the instance from the hops read
    /// (`requicken_nested`).
    pub(super) fn get_field_nested_miss<>(cx, r, ip, i, view) {
        requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, NESTED_SITE));
        let Some(value) = (unsafe { nested_hit_in_lane(cx, r, ip, i) }) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        unsafe { requicken_nested(cx, r, ip, i) };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `lane_get_field` at a site whose reads met a getter (`FieldSiteTier::Getter`): the
    /// getter activation first, whose cache check fails without effect, so a data read the
    /// cached probes answer stays `lane_get_field`'s. An activation without lane-stack room
    /// makes the activations frames first (`script_call_frame_in_lane`), so the read goes on with
    /// the running function's registers read again (the rollup npm scenario's
    /// `childNodeKeys[this.type]` was written to the emptied lane stack, not its frame).
    #[inline(never)]
    pub(super) fn get_field_getter_miss<>(cx, r, ip, i, view) {
        // One walk of the site's accessor entries: a trivial getter's forward, or the getter
        // to call with no second lookup (`getters::lane_getter_step`).
        let read = match getters::lane_getter_step(cx, r, ip, i) {
            getters::GetterStep::Answer(value) => {
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            getters::GetterStep::Read(read) => read,
            getters::GetterStep::Miss => getter_activation_in_lane(cx, r, ip, i),
        };
        match read {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            // A native getter that raised is not called again: the general path raises it.
            Err(next) if (unsafe { vm(cx) }).lane.completion.is_raised() => next,
            Err(_) => resume!(cx, general_step(cx, unsafe { (*cx).registers }, ip, Carried::script_in(cx, view))),
        }
    }
}

/// The private-name site keys of a nested read's two steps, as offsets from its record's
/// address (`LaneFrame::private_slot`): a record spans more bytes than steps, so no other
/// record's key is one of them.
pub(super) const NESTED_STEPS: [usize; 2] = [1, 2];

script_handler! {
    /// A nested `GetField` that also stores its value to a field of `this` (`this.a =
    /// this.b.c`): the read as `lane_get_field` makes it, then the cached write of
    /// `SetThisField`. A read or write the caches do not answer takes the general path,
    /// which repeats the side-effect-free read.
    #[inline(never)]
    pub(super) fn row_get_field_sink<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let (Some(value), Some(this), Some(sink)) = (
            unsafe { field_value_in_lane(cx, r, i) },
            unsafe { this_in_lane(cx, r) },
            code.field_sites.get(i.imm() as usize).and_then(|site| site.sink),
        ) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)));
        };
        let vm = unsafe { vm(cx) };
        if !vm.cached_field_write_hit(code, this, sink.0, value, sink.1) {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)));
        }
        // Adding a property can allocate.
        note_allocation(vm);
        r.set(i.a & quench_runtime::bytecode::REGISTER_MASK, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// What a lane read of a private name of an object resolves to (`get_private_field_miss`).
pub(super) enum PrivateRead {
    Value(Value),
    /// A private accessor's getter, called with the object.
    Getter(Value, Value),
}

/// A named read of `object` that runs no guest code: an array's or a string's `length`, else the data property the
/// plain chain holds (`Vm::plain_named_get`); `None` leaves it to the general read.
fn plain_field_in_lane(vm: &Vm, object: Value, atom: u32) -> Option<Value> {
    if atom == vm.atom.length {
        return vm.array_length_value(object).or_else(|| vm.string_length_value(object));
    }
    vm.plain_named_get(object, atom)
}
