//! Field read rows: the handlers of property reads and their refresh and miss paths.

use super::*;

script_handler! {
    /// The polymorphic row's miss (`POLYMORPHIC_SITE`): a site whose entries moved to the hash
    /// takes the hashed row (`HASHED_SITE`) from now on; every other miss takes it as well, which
    /// reads the hash and misses to `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_polymorphic_miss<>(cx, r, ip, i, view) {
        if unsafe { vm(cx) }.field_site_hashed(i.c) {
            requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, HASHED_SITE));
        }
        sibling!(generated_row!(FIELD_LEAF_READ, ACC_NONE, HASHED_SITE), r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `lane_get_field_holder` past its hint: the site's primary holder entry
    /// (`Vm::primary_record_holder_field_hit`), whose answer becomes the hint. Any other read
    /// takes the holder row (`HOLDER_SITE`).
    #[inline(never)]
    pub(super) fn row_get_field_holder_refresh<THIS: bool>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let Some((object, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, i.b) })
            .and_then(|object| vm.primary_record_holder_field_hit(code, object, i.c).map(|value| (object, value)))
        else {
            sibling!(generated_row!(FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE), r, ip, Carried::script_in(cx, view))
        };
        set_prototype_hint(ip, |owned| vm.hold_holder_hint(owned, i.imm(), object, value, NO_CALL_LINK));
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The generated string read (`generated_row` at `STRING_SITE`) past its hint: the site's `String.prototype` entry
    /// (`Vm::string_prototype_field_hit`), whose answer becomes the hint. Any other read
    /// takes the general step.
    #[inline(never)]
    pub(super) fn row_get_field_string_refresh<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let base = r.get(i.b);
        let Some(value) = vm.heap_reads().is_string(base).then(|| vm.string_prototype_field_hit(i.c)).flatten() else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        set_prototype_hint(ip, |owned| vm.hold_string_hint(owned, i.imm(), value, NO_CALL_LINK));
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The own-constant row's miss (`OWN_CONSTANT_REGISTER`): another object, or the object was
    /// written. The site never holds an own constant again and reads as its tier decides.
    /// Out of line, so the row's hit path makes no call and saves no register.
    #[inline(never)]
    #[cold]
    pub(super) fn refuse_own_constant_row<>(cx, r, ip, i, view) {
        let _ = i;
        unsafe { vm(cx) }.refuse_own_constant(ip.addr());
        requicken(ip, own_formed_handler::<false>(None));
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// The generated held read at `HELD_CELL_REGISTER` past its hint: the site's holder entry
    /// (`Vm::cell_holder_field_hit`), whose answer becomes the hint. A miss takes
    /// the holder row (`HOLDER_SITE`), which moves the record on.
    #[inline(never)]
    pub(super) fn row_get_field_holder_cell_refresh<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let base = r.get(i.b);
        let Some(value) = vm.cell_holder_field_hit(code, base, i.c) else {
            sibling!(generated_row!(FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE), r, ip, Carried::script_in(cx, view))
        };
        set_prototype_hint(ip, |owned| vm.hold_holder_hint(owned, i.imm(), base, value, NO_CALL_LINK));
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A `GetField`'s first run: a read of `name` or `length` can enter prototype lookup
    /// mode (`Vm::reads_function_info`), which only `lane_get_field`'s general probe
    /// prepares, so such a site keeps it; any other takes the own-field row (`own_formed_handler`).
    #[inline(never)]
    pub(super) fn row_get_field_first<>(cx, r, ip, i, view) {
        if quench_runtime::bytecode::FieldBase(i.b).local_index().is_some() {
            if let Some(handler) = local_field_handler(cx, i) {
                requicken(ip, handler);
            }
            sibling!(row_get_field_general, r, ip, Carried::script_in(cx, view))
        }
        let vm = unsafe { vm(cx) };
        if vm.is_private_name(i.imm()) && i.b != quench_runtime::bytecode::FieldBase::NESTED {
            // The private field row of the base; a local base reads through the general private read.
            let private: Handler = single_base_handler(i.b,
                generated_row!(FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_THIS),
                generated_row!(FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_REGISTER),
                protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::PRIVATE | protocol_misses::private::GET_PRIVATE_FIELD as u16 }>());
            requicken(ip, private);
            sibling!(private, r, ip, Carried::script_in(cx, view))
        }
        // `name` reads take the own-field handlers: an own hit needs the receiver's exact shape
        // to hold `name` as a data slot the general read recorded, which a function's unprepared
        // `name` never is (it is no slot until `prepare_function_info_prototypes` makes it one),
        // and every miss still reaches the general read, which prepares it. `user.name` then
        // costs an own read, not the general probe.
        if vm.reads_function_info(i.imm()) && i.imm() == vm.atom.length {
            // A register's `length` is most often an array's, which no function information
            // can answer.
            let handler: Handler = if i.imm() == vm.atom.length
                && quench_runtime::bytecode::FieldBase(i.b).register_index().is_some()
                && i.b != quench_runtime::bytecode::FieldBase::NESTED
            {
                generated_row!(FIELD_LEAF_READ, ACC_NONE, ARRAY_LENGTH_SITE)
            } else {
                general_handler(i.b)
            };
            requicken(ip, handler);
            sibling!(handler, r, ip, Carried::script_in(cx, view))
        }
        // The generated own read of the form of no particular hint, which binds the lane's
        // object records on its first miss where they are not yet bound.
        let (this, register) = (own_formed_handler::<true>(None), own_formed_handler::<false>(None));
        let own = single_base_handler(i.b, this, register, row_get_field_miss);
        requicken(ip, own);
        sibling!(own, r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The generated `length` row's miss (`ARRAY_LENGTH_SITE`, `STRING_LENGTH_SITE`): an array in a
    /// form the row does not read answers its length (`Vm::array_length_value`); then a string
    /// primitive's length (`Vm::string_length`), whose site takes the string row. Any other receiver
    /// `length_read` answers (an arguments object's or a user function's own `length`, a typed view's
    /// geometry) takes the host read row (`TYPED_LENGTH_SITE`). A plain object's own `length` data slot
    /// (`{ length: n }`) answers its value and takes the own-field row. The general step reads the rest.
    #[inline(never)]
    pub(super) fn row_length_other<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let receiver = r.get(i.b);
        if let Some(length) = vm.array_length_value(receiver) {
            r.set(i.a, length);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        if let Some(length) = vm.string_length(receiver) {
            // A site that reads a string's length mostly reads strings, as a scan over one does.
            requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, STRING_LENGTH_SITE));
            r.set(i.a, Value::length(length));
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        if let Some(length) = length_read(vm, receiver) {
            // A site that reads such a `length` mostly reads these receivers, as a loop over a typed array does.
            requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, TYPED_LENGTH_SITE));
            r.set(i.a, length);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        let code = unsafe { &*(*cx).code };
        if let Some(value) = vm.primary_own_field_hit(code, receiver, i.c) {
            // A site that read a plain object's own `length` mostly reads such objects: the own-field handler.
            if quench_runtime::bytecode::FieldBase(i.b).register_index().is_some() && i.b != quench_runtime::bytecode::FieldBase::NESTED {
                requicken(ip, own_formed_handler::<false>(None));
            }
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// The general read of a nested or local base (`general_handler`): the in-place probe
    /// (`field_value_in_lane`) answers it; a read it leaves is a getter's or a proxy's activation
    /// (`getter_activation_in_lane`), and anything else takes the general step.
    #[inline(never)]
    pub(super) fn row_get_field_general<>(cx, r, ip, i, view) {
        let Some(value) = (unsafe { field_value_in_lane(cx, r, i) }) else {
            return match getter_activation_in_lane(cx, r, ip, i) {
                Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                // A native getter that raised is not called again: the general path raises it.
                Err(next) if (unsafe { vm(cx) }).lane.completion.is_raised() => next,
                Err(_) => resume!(cx, general_step(cx, unsafe { (*cx).registers }, ip, Carried::script_in(cx, view))),
            };
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A miss of a single-entry read (the own-field row, `lane_get_field_holder`, `_inherited`): a nested record moves to
    /// `lane_get_field`, one whose site went polymorphic to `POLYMORPHIC_SITE`,
    /// one whose primary entry names a prototype holder to `lane_get_field_holder`, one with
    /// an inherited entry to the generated inherited read; the read itself takes
    /// `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_get_field_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let base = unsafe { single_field_base_in_lane(cx, r, i.b) };
        let string_base = base.is_some_and(|base| {
            (unsafe { vm(cx) }).heap_reads().is_string(base)
        });
        if let Some(handler) = local_field_handler(cx, i) {
            requicken(ip, handler);
            sibling!(row_get_field_general, r, ip, Carried::script(cx))
        }
        let geometry_base = base.is_some_and(|base| geometry_read_in_lane(unsafe { vm(cx) }, base, i.imm()).is_some());
        let handler: Option<Handler> = match field_site_tier_in_lane(unsafe { vm(cx) }, code, i) {
            // A site that read a typed array's, DataView's, Map's or Set's geometry mostly
            // reads such views, as a loop over one does: the host read row answers it first.
            _ if geometry_base => Some(single_base_handler(
                i.b,
                general_handler(i.b),
                generated_row!(FIELD_LEAF_READ, ACC_NONE, GEOMETRY_SITE),
                general_handler(i.b),
            )),
            // A string primitive reads `String.prototype`, whatever tier its entries name,
            // where the site admits that read; any other read of one is the general read's.
            _ if string_base && (unsafe { vm(cx) }).string_field_site_cacheable(code, i.imm()) => {
                Some(single_base_handler(
                    i.b,
                    protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
                    generated_row!(FIELD_LEAF_READ, ACC_NONE, STRING_SITE),
                    protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
                ))
            }
            _ if string_base => Some(general_handler(i.b)),
            // A number primitive reads `Number.prototype` where the site admits that read, as the
            // string arm does; a `this` or nested base takes the general read.
            _ if base.is_some_and(|base| base.as_number().is_some())
                && (unsafe { vm(cx) }).number_field_site_cacheable(code, i.imm()) =>
            {
                Some(single_base_handler(
                    i.b,
                    general_handler(i.b),
                    generated_row!(FIELD_LEAF_READ, ACC_NONE, NUMBER_SITE),
                    general_handler(i.b),
                ))
            }
            FieldSiteTier::Nested if nested_row_site(unsafe { vm(cx) }, code, i) => Some(generated_row!(FIELD_LEAF_READ, ACC_NONE, NESTED_SITE)),
            FieldSiteTier::Nested => Some(protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_NESTED as u16 }>()),
            FieldSiteTier::General => Some(general_handler(i.b)),
            // A getter's own-field hint is the generated read (`GETTER_THIS`, `GETTER_REGISTER`); a
            // local base, which no row names, reads through the getter's activation.
            FieldSiteTier::Getter => Some(single_base_handler(
                i.b,
                generated_row!(FIELD_LEAF_READ, ACC_NONE, GETTER_THIS),
                generated_row!(FIELD_LEAF_READ, ACC_NONE, GETTER_REGISTER),
                get_field_getter_miss as Handler,
            )),
            FieldSiteTier::Polymorphic if is_single_field_base(i.b) =>
                Some(generated_row!(FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE) as Handler),
            FieldSiteTier::Polymorphic => Some(general_handler(i.b)),
            // A receiver outside the object records, such as a function, takes the cell lookup.
            FieldSiteTier::Holder
                if base.is_some_and(|object| object.direct_object_index().is_none()) =>
            {
                Some(if quench_runtime::bytecode::FieldBase(i.b).register_index().is_some() {
                    generated_row!(FIELD_LEAF_READ, ACC_NONE, HELD_CELL_REGISTER)
                } else {
                    general_handler(i.b)
                })
            }
            FieldSiteTier::Holder => Some(single_base_handler(
                i.b,
                generated_row!(FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS),
                generated_row!(FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER),
                general_handler(i.b),
            )),
            FieldSiteTier::Inherited => Some(single_base_handler(
                i.b,
                generated_row!(FIELD_LEAF_READ, ACC_NONE, INHERITED_THIS),
                generated_row!(FIELD_LEAF_READ, ACC_NONE, INHERITED_REGISTER),
                general_handler(i.b),
            )),
            // A receiver outside the object records, such as a function, reads its own slot by the
            // receiver's layout id, which the record's hint holds (a loop header's keeps none).
            FieldSiteTier::Own
                if base.is_some_and(|object| object.direct_object_index().is_none()) =>
            {
                match base.and_then(|object| (unsafe { vm(cx) }).cell_own_hint(object, i.c)) {
                    Some((layout, slot)) if !holds_loop_site(ip) => {
                        set_record_hint(ip, layout, slot);
                        // A tagged arena run is a fixed form: the row folds the layout's form test and the slot decode.
                        use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
                        let form = quench_runtime::tier_surface::layouts::auxiliary(layout) & (EXTRAS_FORM | INLINE_FORM | NARROW_FORM);
                        let run = form == 0;
                        Some(if run && !quench_runtime::vm::switches::float_slots() {
                            single_base_handler(i.b, generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_RUN_THIS),
                                generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_RUN_REGISTER), general_handler(i.b))
                        } else if run {
                            single_base_handler(i.b, generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_FLOAT_RUN_THIS),
                                generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_FLOAT_RUN_REGISTER), general_handler(i.b))
                        } else if form == EXTRAS_FORM && quench_runtime::vm::switches::float_slots() {
                            single_base_handler(i.b, generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_FLOAT_EXTRAS_THIS),
                                generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_FLOAT_EXTRAS_REGISTER), general_handler(i.b))
                        } else if form == EXTRAS_FORM {
                            single_base_handler(i.b, generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_THIS),
                                generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_REGISTER), general_handler(i.b))
                        } else {
                            single_base_handler(i.b, generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_OWN_THIS),
                                generated_row!(FIELD_LEAF_READ, ACC_NONE, CELL_OWN_REGISTER), general_handler(i.b))
                        })
                    }
                    // A site that cached nothing yet (its first read, before the general read
                    // below records an entry) keeps its record: the next miss decides by the entry,
                    // a prototype's method (`a.includes`) the held row.
                    _ if (unsafe { vm(cx) }).field_site_empty(i.c) => None,
                    // A function's own field the layout does not hold: the cached read.
                    _ => Some(single_base_handler(
                        i.b,
                        generated_row!(FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_THIS),
                        generated_row!(FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_REGISTER),
                        general_handler(i.b),
                    )),
                }
            }
            FieldSiteTier::Own => None,
        };
        if let Some(handler) = handler {
            requicken(ip, handler);
        }
        sibling!(row_get_field_general, r, ip, Carried::script_in(cx, view))
    }
}
