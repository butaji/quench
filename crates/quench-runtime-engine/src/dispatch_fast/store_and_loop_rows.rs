//! Store and loop rows: field stores, binary jumps and loop headers and their miss paths.

use super::*;

script_handler! {
    /// `GetField` of a private name (`Vm::is_private_name`) from a register or `this`, which
    /// no field cache records (`row_get_field_first`): the object's private field under
    /// the name's brand at this record (`private_brand_in_lane`). Any other read, a private
    /// method's or accessor's included, takes `lane_get_field`.
    #[inline(never)]
    pub(super) fn get_private_field_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let element_read = |element: quench_runtime::vm::private_site_home::PrivateElement, object: Value| match element {
            quench_runtime::vm::private_site_home::PrivateElement::Method(value) => PrivateRead::Value(value),
            quench_runtime::vm::private_site_home::PrivateElement::Getter(getter) => PrivateRead::Getter(object, getter),
        };
        let read = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }.and_then(|object| {
            {
                // A site whose name belongs to a class evaluated once
                // (`PrivateClasses::unique_name`): the receiver's shape names the private key
                // with that class's home, the site's for good, so it proves the brand. The
                // record's hint holds the field's shape and slot (`hint_private_field`), the
                // site's entry a method's or accessor's brand.
                let vm = unsafe { vm(cx) };
                if vm.private.classes.unique_name(i.imm()) {
                    let data = vm.object_data(object)?;
                    let shape = data.shape();
                    let hint = i.field_hint();
                    if shape == hint.receiver {
                        return vm.heap_reads().property_get(data, usize::from(hint.slot)).map(PrivateRead::Value);
                    }
                    if let Some(element) = vm.private.site_homes.unique_element(ip.addr(), shape) {
                        return Some(element_read(element, object));
                    }
                }
            }
            if let Some(slot) = private_field_slot_in_lane(cx, ip, code, object, i.imm()) {
                let vm = unsafe { vm(cx) };
                let data = vm.object_data(object)?;
                hint_private_field(vm, ip, i.imm(), data.shape(), slot);
                return vm.heap_reads().property_get(data, slot).map(PrivateRead::Value);
            }
            let brand = private_brand_in_lane(cx, ip, code, i.imm())?;
            let vm = unsafe { vm(cx) };
            match vm.private_field(object, brand) {
                Some(value) => Some(PrivateRead::Value(value)),
                // A method or accessor of a brand the object carries (`Vm::site_private_element`).
                None if vm.has_private_name(object, brand) => {
                    let element = vm.site_private_element(ip.addr(), brand, object)?;
                    // The brand is the shape's (a key under the brand's home), so the site's
                    // next reads of this shape answer the element from the shape alone, where
                    // the home is the class's that owns the name.
                    if let Some(shape) = vm.object_data(object).map(|data| data.shape())
                        && vm.private_shape_cacheable(shape)
                        && vm.private.classes.register(i.imm(), brand.home)
                    {
                        vm.private.site_homes.record_brand_shape(ip.addr(), brand.home, shape);
                    }
                    Some(element_read(element, object))
                }
                None => None,
            }
        });
        match read {
            Some(PrivateRead::Value(value)) => {
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            // The getter runs as the read's activation, as a cached accessor's does.
            Some(PrivateRead::Getter(object, getter)) => match activate_getter_in_lane(cx, r, ip, getter, object, None) {
                Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                Err(next) => next,
            },
            None => resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view))),
        }
    }
}

/// The store of `value` to the private field `i.imm()` of `object` at the record `ip`, made in place
/// (`LaneFrame::private_slot`): the slot under the record's brand. `false`, before any effect, leaves
/// the store, a private accessor's or method's included, to the general path.
#[inline(never)]
fn private_store_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    object: Value,
    i: &LaneInstruction,
    value: Value,
) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let Some(slot) =
        lane_frame::LaneFrame::<ACC_NONE>::private_slot(cx, ip.addr(), code, object, i.imm())
    else {
        return false;
    };
    let vm = unsafe { vm(cx) };
    vm.store_property_slot(object, slot, value);
    // Adding a property can allocate.
    note_allocation(vm);
    true
}

script_handler! {
    /// A register's store past its generated row (`GENERAL_SITE`, `POLY_SITE`, `ADD_SITE`): a private
    /// name's store is made in place (`private_store_in_lane`); any other store takes the general step.
    #[inline(never)]
    pub(super) fn row_set_object_field_miss<>(cx, r, ip, i, view) {
        if unsafe { vm(cx) }.is_private_name(i.imm()) && private_store_in_lane(cx, ip, r.get(i.b), i, r.get(i.a)) {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// `row_set_object_field_miss` for `SetThisField` and `SetThisFieldStrict`, on `this`.
    #[inline(never)]
    pub(super) fn row_set_this_field_miss<>(cx, r, ip, i, view) {
        let Some(this) = (unsafe { this_in_lane(cx, r) }) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        if unsafe { vm(cx) }.is_private_name(i.imm()) && private_store_in_lane(cx, ip, this, i, r.get(i.a)) {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// A store whose site has proved neither its add nor its shape (`UNREAD`, `TRACKED_SITE`,
    /// `NARROW_SITE`) missed its row and its VM store: the site the record moves to, by what the
    /// site observed (`ADD_SITE`, `POLY_SITE`, `GENERAL_SITE`), then the general write's
    /// activation path.
    #[inline(never)]
    pub(super) fn row_set_field_classify<OP: u16, THIS: bool>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let polymorphic = vm.field_site_polymorphic(i.c);
        let adds = vm.field_site_adds(i.c);
        // A receiver outside the object records (a RegExp's or a function's cell) hits the own
        // store's logged path only at one shape, so a polymorphic site of one takes the general
        // cached write from now on.
        let cell_receiver = !THIS && r.get(i.b).direct_object_index().is_none() && vm.is_object_like(r.get(i.b));
        // A private field's store takes the private element path (`row_set_object_field_miss`).
        let handler: Option<Handler> = if vm.is_private_name(i.imm()) {
            Some(generated_row!(OP, ACC_NONE, GENERAL_SITE))
        } else if adds && !polymorphic && vm.field_add_atom_eligible(i.imm()) {
            Some(generated_row!(OP, ACC_NONE, ADD_SITE))
        } else if polymorphic && !cell_receiver {
            Some(generated_row!(OP, ACC_NONE, POLY_SITE))
        } else if adds || polymorphic {
            Some(generated_row!(OP, ACC_NONE, GENERAL_SITE))
        } else {
            None
        };
        if let Some(handler) = handler {
            requicken(ip, handler);
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// The comparison jump's miss arm (`Miss::CompareChain`), for a pair its generated row leaves:
    /// the relations the lane decides without guest code (`relation_other`); any other takes
    /// the general path. Out of line, so the staged case keeps few values live.
    #[inline(never)]
    pub(super) fn binary_false_chain_miss<BACKWARD: bool>(cx, r, ip, i, view) {
        let (Some(left), Some(right)) =
            (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c))
        else {
            return exit(ip);
        };
        // SAFETY: the record is a comparison record of the running view.
        unsafe { note_operands(cx, ip, left, right) };
        let Some(holds) = relation_other(u32::from(i.a), left, right) else {
            return exit(ip);
        };
        jump_on_edge!(cx, r, ip, BACKWARD, holds_edge(holds), Carried::script_in(cx, view))
    }
}

/// The strict operators `lane_jump_strict_constant_false` decides.
pub(super) const STRICT_INEQUALITY_OPERATOR: u32 =
    oxc_ast::ast::BinaryOperator::StrictInequality as u32;

script_handler! {
    /// A loop's backward jump in compiled execution (`LoopSite`): the jump's safepoint, then
    /// the loop's native code once the jump is hot and the region compiled. Native code
    /// resumes the lane where control leaves the region, or leaves to the general path at an
    /// instruction outside its subset; a run its entry guards decline takes the jump.
    pub(super) fn loop_jump_miss<>(cx, r, ip, i, view) {
        let site = i.loop_site();
        if site.diagnostics {
            site.counters.lane_backedge_count
                .set(site.counters.lane_backedge_count.get().saturating_add(1));
        }
        // SAFETY: the site records the distance to a validated jump target.
        let header = unsafe { ip.byte_offset(site.jump) };
        // SAFETY: the region carries its validated header and latch PCs, and
        // every instruction record remains contiguous in this lane view.
        let at = |pc: u32| unsafe { header.offset(pc as isize - site.header as isize) };
        if script_fuel_out(cx) {
            return safepoint_at(ip, header, Slot::unset());
        }
        // A refused compile (`LoopSite::refuse_warming`) is one epoch compare and a countdown: the back edge is a plain jump.
        if site.refused_now() {
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A loop inside an admitted loop that still enters native code runs as plain jumps there: the outermost
        // such loop takes the region (`install_loop_sites`), and this one neither warms up nor enters its own.
        if site.inside_admitted_loop() && loop_tier::defers_to_enclosing(site) {
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        if site.interprets() {
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A site backing off after declined entries runs the header as a declined entry does
        // (`LoopSite::note_decline`).
        if site.skips_entry() {
            lane_at_header!(cx, r, header, site)
        }
        // The header rule (`enter_loop_body`): a ready body first, then the region.
        if let Some(attempt) = loop_body::enter_loop_body(cx, r, ip, site) {
            lane_attempt!(cx, r, attempt);
        }
        // A loop whose body is still to come keeps its backward jump, which a loop no region
        // runs would otherwise retire before the body is planned.
        if unsafe { vm(cx) }.programs.js_jit_lane_methods_enabled() && site.body.borrow().pending() && site.region.get().is_none() {
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A loop no region runs takes its plain jump from now on.
        if site.promotion_only {
            loop_retire_in_lane(cx, ip, site);
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        if site.analysis_failure.is_some_and(|failure| !failure.is_call_boundary()) {
            // An instruction no region runs leaves the loop to a body, which runs what it can
            // natively and leaves at the rest (`loop_body::offer_body`).
            if loop_body::offer_body(cx, r, site) { next!(cx, r, header, Carried::script_in(cx, view)) }
            if quench_runtime::fallback::on() { crate::compiled::fallback_sites::loop_rejected(cx, site); }
            loop_retire_in_lane(cx, ip, site);
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        if !site.may_run_natively(unsafe { vm(cx) }.heap_reads().memory_policy()) {
            loop_retire_in_lane(cx, ip, site);
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        let region = match site.region.get() {
            Some(region) => region,
            // The calls do not run inlined: the loop leaves at them, as at any other call.
            None => match loop_tier::method_call_region_in_lane(cx, site) {
                Some(region) => site.region.get_or_init(|| region),
                // A call no region runs (a native's, a callee the inliner cannot take) is a
                // loop body's: the body planner inlines what it knows (`native_calls`) and
                // starts at the header, so the loop runs natively without a function entry.
                None if loop_body::offer_body(cx, r, site) => next!(cx, r, header, Carried::script_in(cx, view)),
                None => {
                    site.entering.set(false);
                    loop_retire_in_lane(cx, ip, site);
                    next!(cx, r, header, Carried::script_in(cx, view))
                }
            },
        };
        match loop_native_in_lane(cx, r, ip, header, site, region) {
            LoopAttempt::Declined => lane_at_header!(cx, r, header, site),
            LoopAttempt::At(next) => next!(cx, r, next, Carried::script_in(cx, view)),
            LoopAttempt::Leave(next) => next,
            LoopAttempt::Resumed(resumed) => resume!(cx, resumed),
            LoopAttempt::Carry(registers, next, carried) => next!(cx, registers, next, carried),
        }
    }
}

/// What a loop site's native attempt leaves the lane to do.
pub(super) enum LoopAttempt {
    /// Nothing ran natively: the header record runs as the interpreter's.
    Declined,
    /// Continue at this record.
    At(Ip),
    /// Return this from the handler: an exit, or a safepoint's continuation.
    Leave(Ip),
    /// Continue in the activation this completion resumes.
    Resumed(Resumed),
    /// Continue at this record of these registers with this carried state.
    Carry(Registers, Ip, Carried),
}

script_handler! {
    /// A loop's header record while its site holds it (`loop_hold_header_in_lane`): arriving at
    /// the header enters the loop's native code as its backward jump does, and otherwise
    /// runs the record's own handler.
    pub(super) fn loop_header_miss<>(cx, r, ip, i, view) {
        // SAFETY: a record runs this handler only while a site holds it.
        let site = unsafe { &*header_site_in_lane(ip) };
        if !script_below_floor(cx)
            && let Some(attempt) = loop_body::enter_loop_body(cx, r, ip, site)
        {
            lane_attempt!(cx, r, attempt);
        }
        if !script_below_floor(cx)
            && site.enters()
            && let Some(region) = site.active_region()
        {
            match loop_native_in_lane(cx, r, ip, ip, site, region) {
                LoopAttempt::Declined => {}
                LoopAttempt::At(next) => next!(cx, r, next, Carried::script_in(cx, view)),
                LoopAttempt::Leave(next) => return next,
                LoopAttempt::Resumed(resumed) => resume!(cx, resumed),
                LoopAttempt::Carry(registers, next, carried) => next!(cx, registers, next, carried),
            }
        }
        lane_at_header!(cx, r, ip, site)
    }
}
