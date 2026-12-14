//! Field definition rows: defining fields, private names and property records.

use super::*;

struct LaneLocalFieldMiss<'a> {
    cx: *mut LaneContext,
    ip: Ip,
    i: &'a LaneInstruction,
    tier: FieldSiteTier,
}

impl quench_runtime::staged::property::LocalFieldMiss for LaneLocalFieldMiss<'_> {
    type Value = Value;

    #[inline]
    fn target_object(&self) -> Option<Value> {
        let slot = quench_runtime::bytecode::FieldBase(self.i.b).local_index()?;
        plain_local_operand(self.cx, slot)
    }

    #[inline]
    fn site_tier(&self) -> quench_runtime::staged::property::LocalFieldTier {
        use quench_runtime::staged::property::LocalFieldTier;
        match self.tier {
            FieldSiteTier::Own => LocalFieldTier::Own,
            FieldSiteTier::Holder => LocalFieldTier::Holder,
            FieldSiteTier::Inherited => LocalFieldTier::Inherited,
            FieldSiteTier::Nested
            | FieldSiteTier::General
            | FieldSiteTier::Getter
            | FieldSiteTier::Polymorphic => LocalFieldTier::Other,
        }
    }

    #[inline]
    fn hit_own(&mut self, object: Value) -> Option<Value> {
        // SAFETY: `self.cx` and its program outlive the lane run.
        returning_field_hit::<RETURNING_FIELD_OWN>(
            unsafe { vm(self.cx) },
            unsafe { &*(*self.cx).code },
            object,
            self.i.c,
        )
    }

    #[inline]
    fn hit_holder(&mut self, object: Value) -> Option<Value> {
        // SAFETY: `self.cx` and its program outlive the lane run.
        returning_field_hit::<RETURNING_FIELD_HOLDER>(
            unsafe { vm(self.cx) },
            unsafe { &*(*self.cx).code },
            object,
            self.i.c,
        )
    }

    #[inline]
    fn hit_inherited(&mut self, object: Value) -> Option<Value> {
        // SAFETY: `self.cx` and its program outlive the lane run.
        returning_field_hit::<RETURNING_FIELD_INHERITED>(
            unsafe { vm(self.cx) },
            unsafe { &*(*self.cx).code },
            object,
            self.i.c,
        )
    }

    #[inline]
    fn bind_own(&mut self, object: Value) {
        local_fields::bind_local_field_hint(self.cx, self.ip, object, self.i.c);
    }

    #[inline]
    fn plain(&mut self, object: Value) -> Option<Value> {
        // SAFETY: `self.cx` is the running lane's context.
        plain_field_in_lane(unsafe { vm(self.cx) }, object, self.i.imm())
    }
}

/// The local slot's field read at `ip` (`local_field_miss`): its value written to `i.a`, the record after it
/// continuing. `None` where the staged miss answers nothing, which `row_get_field_miss` takes.
fn local_field_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let tier = field_site_tier_in_lane(unsafe { vm(cx) }, code, i);
    let mut stage = LaneLocalFieldMiss { cx, ip, i, tier };
    let value = quench_runtime::staged::property::step_local_field_miss_of(&mut stage)?;
    r.set(i.a, value);
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

miss_projection! { @script
    /// The miss arm of a `GetField` of a local slot's row (`local_field_handler`), resolved via
    /// `staged::property::step_local_field_miss_of`. Any other read goes through
    /// `row_get_field_miss`, which may move the record to a fitting handler and makes the general read.
    pub(crate) fn local_field_miss<>(cx, r, ip, i, view) chain [
        let Some(resumed) = local_field_resumed(cx, r, ip, i), else sibling!(row_get_field_miss);
        resume resumed
    ]
}

/// The nested read's hit: its record requickened, the value written; `None` where the general read takes it.
fn get_field_nested_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_SITE), rewrite::Rule::Quicken);
    let value = unsafe { nested_hit_in_lane(cx, r, ip, i) }?;
    unsafe { requicken_nested(cx, r, ip, i) };
    r.set(i.a, value);
    Some(Resumed::At(r, following(ip), Carried::script_in(cx, view)))
}

miss_projection! {
    /// A nested `GetField` whose steps hit their entries without guest code
    /// (`nested_hit_in_lane`); any other read takes the general row (`general_step_in_lane`). A miss
    /// retires a formed instance to `NESTED_SITE`, and a hit re-chooses the instance from the hops read
    /// (`requicken_nested`).
    pub(crate) fn get_field_nested_miss<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = get_field_nested_step(cx, r, ip, i, view), else general; resume resumed ]
}

/// The getter read of a site whose reads met a getter, as the general read answers it.
fn getter_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    // One walk of the site's accessor entries: a trivial getter's forward, or the getter
    // to call with no second lookup (`getters::lane_getter_step`).
    let read = match getters::lane_getter_step(cx, r, ip, i) {
        getters::GetterStep::Answer(value) => {
            r.set(i.a, value);
            return Resumed::At(r, following(ip), Carried::script_in(cx, view));
        }
        getters::GetterStep::Read(read) => read,
        getters::GetterStep::Miss => getter_activation_in_lane(cx, r, ip, i),
    };
    match read {
        Ok((registers, base)) => Resumed::At(registers, base, Carried::script_in(cx, view)),
        // A native getter that raised is not called again: the general path raises it.
        Err(next) if (unsafe { vm(cx) }).lane.completion.is_raised() => Resumed::Exit(next),
        Err(_) => general_step(cx, unsafe { (*cx).registers }, ip, Carried::script_in(cx, view)),
    }
}

miss_projection! {
    /// `lane_get_field` at a site whose reads met a getter (`FieldSiteTier::Getter`): the
    /// getter activation first, whose cache check fails without effect, so a data read the
    /// cached probes answer stays `lane_get_field`'s. An activation without lane-stack room
    /// makes the activations frames first (`script_call_frame_in_lane`), so the read goes on with
    /// the running function's registers read again (the rollup npm scenario's
    /// `childNodeKeys[this.type]` was written to the emptied lane stack, not its frame).
    #[inline(never)]
    pub(crate) fn get_field_getter_miss<>(cx, r, ip, i, view)
        chain [ resume getter_step(cx, r, ip, i, view) ]
}

/// The private-name site keys of a nested read's two steps, as offsets from its record's
/// address (`LaneFrame::private_slot`): a record spans more bytes than steps, so no other
/// record's key is one of them.
pub(super) const NESTED_STEPS: [usize; 2] = [1, 2];

/// The read of the sink's value and the cached write of it, the record's result written; `None` where the
/// general path takes the read again.
fn sink_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (Some(value), Some(this), Some(sink)) = (
        unsafe { field_value_in_lane(cx, r, i) },
        unsafe { this_in_lane(cx, r) },
        code.field_sites.get(i.imm() as usize).and_then(|site| site.sink),
    ) else {
        return None;
    };
    let vm = unsafe { vm(cx) };
    if !vm.cached_field_write_hit(code, this, sink.0, value, sink.1) {
        return None;
    }
    // Adding a property can allocate.
    note_allocation(vm);
    r.set(i.a & quench_runtime::bytecode::REGISTER_MASK, value);
    Some(Resumed::At(r, following(ip), Carried::script_in(cx, view)))
}

miss_projection! {
    /// A nested `GetField` that also stores its value to a field of `this` (`this.a =
    /// this.b.c`): the read as `lane_get_field` makes it, then the cached write of
    /// `SetThisField`. A read or write the caches do not answer takes the general path,
    /// which repeats the side-effect-free read.
    #[inline(never)]
    pub(super) fn row_get_field_sink<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = sink_step(cx, r, ip, i, view), else general; resume resumed ]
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
        return vm
            .array_length_value(object)
            .or_else(|| vm.string_length_value(object));
    }
    vm.plain_named_get(object, atom)
}
