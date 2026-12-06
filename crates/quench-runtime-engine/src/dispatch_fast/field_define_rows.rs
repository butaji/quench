//! Field definition rows: defining fields, private names and property records.

use super::*;

script_handler! {
    /// A nested `GetField` whose steps hit their entries without guest code
    /// (`lane_nested_value`); any other read takes the general row (`row_get_field_general`). A miss
    /// retires a formed instance to `NESTED_SITE`, and a hit re-chooses the instance from the hops read
    /// (`requicken_nested`).
    pub(super) fn get_field_nested_miss<>(cx, r, ip, i, view) {
        requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, NESTED_SITE));
        let Some(value) = (unsafe { lane_nested_value(cx, r, ip, i) }) else {
            sibling!(row_get_field_general, r, ip, Carried::script_in(cx, view))
        };
        unsafe { requicken_nested(cx, r, ip, i) };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The general read's miss (`GENERAL_THIS`, `GENERAL_REGISTER`, and the nested or local base):
    /// the general read the row's host read did not answer, which repeats the side-effect-free
    /// lookup, then the activation path of a getter or a proxy.
    #[inline(never)]
    pub(super) fn row_get_field_general<>(cx, r, ip, i, view) {
        // A method read whose receivers find it at different prototype depths (an override in
        // one class, the base's in another) stays here: the site's primary holder entry and its
        // proved inherited entry first, neither of which walks the chain.
        let quick = quench_runtime::bytecode::FieldBase(i.b).register_index().and_then(|register| {
            let vm = unsafe { vm(cx) };
            // SAFETY: the context's program outlives the lane run.
            let code = unsafe { &*(*cx).code };
            let object = r.get(register);
            vm.specialized_operations_enabled(code).then_some(())?;
            vm.primary_record_holder_field_hit(code, object, i.c).or_else(|| vm.proved_inherited_field_hit(code, object, i.c))
        });
        let Some(value) = quick.or_else(|| unsafe { field_value_in_lane(cx, r, i) }) else {
            if let Some(base) = field_read_beside_activations_in_lane(cx, r, i) {
                // A proxy's trap runs as an activation beside the others (`AccessorCall::read_get_trap`);
                // the in-place general read would call it across the native boundary.
                if unsafe { vm(cx) }.proxy_parts(base).is_some() {
                    match getter_activation_in_lane(cx, r, ip, i) {
                        Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                        // A native getter that raised is not called again: the general path raises it.
                        Err(next) if (unsafe { vm(cx) }).lanes.lane_completion.is_raised() => return next,
                        Err(_) => {}
                    }
                }
                sibling!(row_get_field_beside_activations, unsafe { (*cx).registers }, ip, Carried::script_in(cx, view))
            }
            return match getter_activation_in_lane(cx, r, ip, i) {
                Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                Err(next) => next,
            };
        };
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
            Err(next) if (unsafe { vm(cx) }).lanes.lane_completion.is_raised() => next,
            Err(_) => sibling!(row_get_field_general, unsafe { (*cx).registers }, ip, Carried::script_in(cx, view)),
        }
    }
}

script_handler! {
    /// `lane_get_field` past its caches within a frameless activation
    /// (`field_read_beside_activations_in_lane`): the general read made in place
    /// (`unwound_in_place`), so an uncached getter or a proxy makes the activations frames
    /// only when it runs, instead of leaving the lane, which makes them all frames, and a
    /// throw (`undefined.x`) is unwound in the lane.
    #[inline(never)]
    pub(super) fn row_get_field_beside_activations<>(cx, r, ip, i, view) {
        let Some(base) = field_read_beside_activations_in_lane(cx, r, i) else {
            return exit(ip);
        };
        let (atom, site) = (i.imm(), i.c);
        let value = match unwound_in_place(cx, ip, |vm, code| vm.get_field_cached(code, base, atom, site)) {
            Ok(value) => value,
            Err(next) => return next,
        };
        // Guest code the read ran made the activations frames, whose registers these are.
        let r = unsafe { (*cx).registers };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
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
            return exit(ip);
        };
        let vm = unsafe { vm(cx) };
        if !vm.cached_field_write_hit(code, this, sink.0, value, sink.1) {
            return exit(ip);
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

script_handler! {
    /// `DefineField` (`Vm::define_field_cached`), as the general step defines it. A Proxy
    /// receiver's define runs its trap, which a frameless activation leaves to the general path.
    #[inline(never)]
    pub(super) fn define_field_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let object = r.get(i.b);
        // An object record, which is never a proxy, takes its site's proved define inline.
        if vm.proved_field_define_hit(object, i.imm(), r.get(i.a), i.c) {
            // Adding a property can allocate.
            note_allocation(vm);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        if vm.lanes.lane_stack.has_frames() && vm.proxy_parts(object).is_some() {
            return exit(ip);
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let function = running_function_in_lane(cx);
        if let Err(error) = vm.define_field_cached(code, object, i.imm(), r.get(i.a), i.c, function) {
            return raise_in_lane(cx, ip, error, |vm, code| vm.define_field_cached(code, object, i.imm(), r.get(i.a), i.c, function));
        }
        // Adding a property can allocate.
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `DefinePrivateField` (`Vm::initialize_private_field`) of the object in `b` under the home
    /// in `c`, which runs no guest code.
    #[inline(never)]
    pub(super) fn define_private_field_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (object, home) = (r.get(i.b), r.get(i.c));
        // The site's last add from this shape under this home (`PrivateSiteHomes::define_shape`).
        if let Some(data) = vm.object_data(object)
            && let Some(next) = vm.shape_proofs.private_site_homes.define_shape(ip.addr(), home, data.shape())
            && vm.private_element_addable(data)
        {
            vm.add_property(object, r.get(i.a), next);
            note_allocation(vm);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let before = vm.object_data(object).map(|data| data.shape());
        if let Err(error) = vm.initialize_private_field(code, object, home, i.imm(), r.get(i.a)) {
            return raise_in_lane(cx, ip, error, |vm, code| vm.initialize_private_field(code, object, home, i.imm(), r.get(i.a)));
        }
        if let (Some(before), Some(after)) = (before, vm.object_data(object).map(|data| data.shape()))
            && vm.private_shape_cacheable(before)
            && vm.private_shape_cacheable(after)
        {
            vm.shape_proofs.private_site_homes.record_define(ip.addr(), home, before, after);
        }
        // Adding a private element can allocate.
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `MarkPrivateName` (`Vm::mark_private_name`) of the object in `b` under the home in `c`,
    /// which runs no guest code: a constructor's private methods, branded in place where a
    /// general step would materialize the activations it runs beside.
    #[inline(never)]
    pub(super) fn mark_private_name_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (object, home) = (r.get(i.b), r.get(i.c));
        // The site's last brand from this shape under this home (`PrivateSiteHomes::define_shape`);
        // the shape lacks the brand, so the object is not branded yet.
        if object != home
            && let Some(data) = vm.object_data(object)
            && let Some(next) = vm.shape_proofs.private_site_homes.define_shape(ip.addr(), home, data.shape())
            && vm.private_element_addable(data)
        {
            vm.add_property(object, Value::UNDEFINED, next);
            note_allocation(vm);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let before = vm.object_data(object).map(|data| data.shape());
        if let Err(error) = vm.mark_private_name(code, object, home, i.imm()) {
            return raise_in_lane(cx, ip, error, |vm, code| vm.mark_private_name(code, object, home, i.imm()));
        }
        if object != home
            && let (Some(before), Some(after)) = (before, vm.object_data(object).map(|data| data.shape()))
            && before != after
            && vm.private_shape_cacheable(before)
            && vm.private_shape_cacheable(after)
        {
            vm.shape_proofs.private_site_homes.record_define(ip.addr(), home, before, after);
        }
        // Adding a private element can allocate.
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `DefinePropertyRecord`, whose computed key's conversion or a proxy's define may run
    /// guest code. An out-of-domain mode leaves the instruction to the general path before it
    /// has any effect.
    #[inline(never)]
    pub(super) fn define_property_record_miss<>(cx, r, ip, i, view) {
        if let Err(next) = define_property_record_in_place_in_lane(cx, ip, i) {
            return next;
        }
        // Guest code the definition ran made the activations frames, whose registers these are.
        let r = unsafe { (*cx).registers };
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `CheckPrivate` of an object holding the private field under the name's brand at this
    /// record (`private_brand_in_lane`), which proves the check; any other check takes
    /// `general_step_in_lane`.
    #[inline(never)]
    pub(super) fn check_private_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let present = lane_frame::LaneFrame::<ACC_NONE>::private_slot(cx, ip.addr(), code, r.get(i.a), i.imm()).is_some();
        if !present {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `CopyDataProperties` (an object spread or rest) that a plain copy answers
    /// (`Vm::copy_plain_data_properties`), which runs no guest code and cannot throw, so it
    /// runs beside activations; any other copy takes `general_step_in_lane`.
    #[inline(never)]
    pub(super) fn copy_data_properties_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !vm.copy_plain_data_properties(r.get(i.a), r.get(i.b), r.get(i.c)) {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        }
        // The copy can allocate property storage.
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `PrivateIn` (`#x in object`) of an object with its own data (`Vm::object_data`): whether
    /// it carries the name's brand at this record (`private_brand_in_lane`), a field's or a
    /// method's. Any other operand, which may raise, takes `general_step_in_lane`.
    #[inline(never)]
    pub(super) fn private_in_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let object = r.get(i.b);
        let atom = i.imm();
        // A site whose name belongs to a class evaluated once answers a shape it saw carry the
        // name from the shape alone (`PrivateSiteHomes::unique_carrier`).
        let known = {
            let vm = unsafe { vm(cx) };
            vm.shape_proofs.private_classes.unique_name(atom)
                && vm.object_data(object).is_some_and(|data| vm.shape_proofs.private_site_homes.unique_carrier(ip.addr(), data.shape()))
        };
        let carries = if known { Some(true) } else { private_brand_in_lane(cx, ip, code, atom).and_then(|brand| {
            let vm = unsafe { vm(cx) };
            let shape = vm.object_data(object)?.shape();
            let carries = vm.has_private_name(object, brand);
            if carries && vm.private_shape_cacheable(shape) && vm.shape_proofs.private_classes.register(atom, brand.home) {
                match vm.private_field_slot(object, brand) {
                    Some(slot) => vm.shape_proofs.private_site_homes.record_field_slot(ip.addr(), brand.home, shape, slot, true),
                    None => vm.shape_proofs.private_site_homes.record_brand_shape(ip.addr(), brand.home, shape),
                }
            }
            Some(carries)
        }) };
        let Some(carries) = carries else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, Value::boolean(carries));
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
