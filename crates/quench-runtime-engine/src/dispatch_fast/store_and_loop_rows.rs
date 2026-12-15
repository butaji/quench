//! Store and loop rows: field stores, binary jumps and loop headers and their miss paths.

use super::*;
use crate::dispatch_fast::proof::{self, Why};
use crate::dispatch_fast::lane_frame::{EdgeAt, LaneFrame};
use super::row_outcome::resolve_loop_jump_miss;

/// The private field a `GetField` of a private name reads (`Vm::is_private_name`) from its base, or
/// `None` where it reads none: the object's private field under the name's brand at this record
/// (`private_brand_in_lane`), where a hint or a unique name's home answers first.
fn hinted_private_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, object: Value) -> Option<PrivateRead> {
    // A site whose name belongs to a class evaluated once (`PrivateClasses::unique_name`): the
    // receiver's shape names the private key with that class's home, so it proves the brand. The
    // record's hint holds the field's shape and slot (`hint_private_field`).
    let vm = unsafe { vm(cx) };
    if let Some(value) = vm.hinted_private_field(i.field_hint(), object, i.imm()) {
        return Some(PrivateRead::Value(value));
    }
    if vm.private.classes.unique_name(i.imm())
        && let Some(element) = vm.private.site_homes.unique_element(ip.addr(), vm.object_data(object)?.shape())
    {
        return Some(private_element_read(element, object));
    }
    None
}

fn private_read(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<PrivateRead> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let object = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) }?;
    if let Some(read) = hinted_private_read(cx, ip, i, object) {
        return Some(read);
    }
    if let Some(value) = hinting_private_field(cx, ip, code, object, i.imm()) {
        return Some(PrivateRead::Value(value));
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
            Some(private_element_read(element, object))
        }
        None => None,
    }
}

/// A private element read as the read answers it: a method's value, or an accessor's getter with the object.
fn private_element_read(element: quench_runtime::vm::private_site_home::PrivateElement, object: Value) -> PrivateRead {
    match element {
        quench_runtime::vm::private_site_home::PrivateElement::Method(value) => PrivateRead::Value(value),
        quench_runtime::vm::private_site_home::PrivateElement::Getter(getter) => PrivateRead::Getter(object, getter),
    }
}

/// `get_private_field_miss`'s outcome: the read's value, its getter's activation (the read's own), or
/// the general step.
fn private_read_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, read: Option<PrivateRead>) -> Resumed {
    match read {
        Some(PrivateRead::Value(value)) => {
            r.set(Register::from_raw(i.a), value);
            Resumed::At(r, following(ip), Carried::script_in(cx, view))
        }
        // The getter runs as the read's activation, as a cached accessor's does.
        Some(PrivateRead::Getter(object, getter)) => {
            Resumed::of_activation(activate_getter_in_lane(cx, r, ip, getter, object, None), Carried::script_in(cx, view))
        }
        None => general_step(cx, r, ip, Carried::script_in(cx, view)),
    }
}

miss_projection! {
    /// `GetField` of a private name (`Vm::is_private_name`) from a register or `this`, which
    /// no field cache records (`row_get_field_first`): the object's private field under
    /// the name's brand at this record (`private_brand_in_lane`). Any other read, a private
    /// method's or accessor's included, takes `lane_get_field`.
    #[inline(never)]
    pub(super) fn get_private_field_miss<>(cx, r, ip, i, view) chain [
        let read = private_read(cx, r, ip, i);
        resume private_read_resumed(cx, r, ip, i, view, read)
    ]
}

/// `row_set_field_classify`'s store row: a table's `nil` store to a key it lacks writes nothing and
/// keeps the site; any other store requickens to the row its site observed (`store_site_row`), then
/// takes the general write's activation path.
fn field_store_resumed<const OP: u16, const THIS: bool, const TYPED: bool>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let vm = unsafe { vm(cx) };
    // A table's `nil` store to a key it lacks writes nothing; the site stays as it is.
    let receiver = if THIS { r.this() } else { r.get(Register::from_raw(i.b)) };
    if TYPED && vm.typed_nil_store_writes_nothing(receiver, i.imm(), r.get(Register::from_raw(i.a))) {
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    if let Some((handler, proof)) = proof::derivation::observed_store::<OP, THIS, TYPED>(cx, r, i) {
        requicken(cx, ip, handler, Why::quicken(proof));
    }
    general_step(cx, r, ip, Carried::script_in(cx, view))
}

/// The site a store's miss moves its record to, by what the site observed (`ADD_SITE`, `POLY_SITE`,
/// `GENERAL_SITE`); `None` where it observed nothing to keep.
pub(super) fn store_site_row<const OP: u16, const THIS: bool, const TYPED: bool>(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Option<LaneRow> {
    let vm = unsafe { vm(cx) };
    let polymorphic = vm.field_site_polymorphic(i.c);
    let adds = vm.field_site_adds(i.c);
    // A receiver outside the object records (a RegExp's or a function's cell) hits the own
    // store's logged path only at one shape, so a polymorphic site of one takes the general
    // cached write from now on.
    let cell_receiver = !THIS && r.get(Register::from_raw(i.b)).direct_object_index().is_none() && vm.is_object_like(r.get(Register::from_raw(i.b)));
    // A private field's store takes the private element path (`row_set_field_miss_path`).
    if vm.is_private_name(Atom::from_raw(i.imm())) {
        Some(lane_row!(generated_row; OP, ACC_NONE, GENERAL_SITE, TYPED))
    } else if adds && !polymorphic && vm.field_add_atom_eligible(i.imm()) {
        Some(lane_row!(generated_row; OP, ACC_NONE, ADD_SITE, TYPED))
    } else if polymorphic && !cell_receiver {
        Some(lane_row!(generated_row; OP, ACC_NONE, POLY_SITE, TYPED))
    } else if adds || polymorphic {
        Some(lane_row!(generated_row; OP, ACC_NONE, GENERAL_SITE, TYPED))
    } else {
        None
    }
}

miss_projection! {
    /// A store whose site has proved neither its add nor its shape (`UNREAD`, `TRACKED_SITE`,
    /// `NARROW_SITE`) missed its row and its VM store: the site the record moves to, by what the
    /// site observed (`ADD_SITE`, `POLY_SITE`, `GENERAL_SITE`), then the general write's
    /// activation path.
    #[inline(never)]
    pub(super) fn row_set_field_classify<OP: u16, THIS: bool>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        // A table's `nil` store to a key it lacks writes nothing; the site stays as it is.
        let receiver = if THIS { r.this() } else { r.get(i.b) };
        if typed_keys(cx) && vm.typed_nil_store_writes_nothing(receiver, i.imm(), r.get(i.a)) {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        let polymorphic = vm.field_site_polymorphic(i.c);
        let adds = vm.field_site_adds(i.c);
        // A receiver outside the object records (a RegExp's or a function's cell) hits the own
        // store's logged path only at one shape, so a polymorphic site of one takes the general
        // cached write from now on.
        let cell_receiver = !THIS && r.get(i.b).direct_object_index().is_none() && vm.is_object_like(r.get(i.b));
        // A private field's store takes the private element path (`row_set_field_miss_path`).
        let handler: Option<LaneRow> = if vm.is_private_name(i.imm()) {
            Some(lane_row!(generated_row; OP, ACC_NONE, GENERAL_SITE))
        } else if adds && !polymorphic && vm.field_add_atom_eligible(i.imm()) {
            Some(lane_row!(generated_row; OP, ACC_NONE, ADD_SITE))
        } else if polymorphic && !cell_receiver {
            Some(lane_row!(generated_row; OP, ACC_NONE, POLY_SITE))
        } else if adds || polymorphic {
            Some(lane_row!(generated_row; OP, ACC_NONE, GENERAL_SITE))
        } else {
            None
        };
        if let Some(handler) = handler {
            requicken(cx, ip, handler);
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

miss_projection! {
    /// The comparison jump's miss arm (`Miss::CompareChain`), for a pair its generated row leaves:
    /// the relations its operator's plan decides without guest code (`Vm::relation_without_guest`); any other takes
    /// the general path. Out of line, so the staged case keeps few values live.
    #[inline(never)]
    pub(super) fn binary_false_chain_miss<BACKWARD: bool>(cx, r, ip, i, view) chain [
        let (Some(left), Some(right)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)), else exit;
        // SAFETY: the record is a comparison record of the running view.
        step unsafe { note_operands(cx, ip, left, right) };
        let Some(holds) = unsafe { vm(cx) }.relation_without_guest(u32::from(i.a), left, right), else exit;
        resume holds_jump_resumed::<BACKWARD>(cx, r, ip, holds, Carried::script_in(cx, view))
    ]
}

pub(super) const STRICT_INEQUALITY_OPERATOR: u32 =
    oxc_ast::ast::BinaryOperator::StrictInequality as u32;

script_handler! {
    /// A loop's backward jump in compiled execution (`LoopSite`): its staged `BackEdge` row over the
    /// lane's frame at the site (`LaneFrame::at_loop_edge`), whose poll is the jump's safepoint and whose
    /// count the site's turn: the plain jump, or the loop's native code once the jump is hot and the region
    /// compiled. Native code resumes the lane where control leaves the region, or leaves to the general
    /// path at an instruction outside its subset; a run its entry guards decline runs the header.
    pub(super) fn loop_jump_miss<>(cx, r, ip, i, view) {
        // The held header's sibling dispatch runs at the header, the record it dispatches.
        let header = jump_header(ip, i.loop_site());
        finish_row!(cx, r, header, i, Carried::script_in(cx, view), resolve_loop_jump_miss(cx, r, ip, i, view));
    }
}

/// The header record a loop site's backward jump at `ip` reaches.
pub(super) fn jump_header(ip: Ip, site: &LoopSite) -> Ip {
    // SAFETY: the site records the distance to a validated jump target.
    unsafe { ip.byte_offset(site.jump) }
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

impl LoopAttempt {
    /// The resumption this attempt makes of the lane at registers `r`, where it continues or leaves. `None`
    /// where nothing ran natively: the header record runs as the interpreter's.
    pub(super) fn resumed(self, cx: *mut LaneContext, r: Registers) -> Option<Resumed> {
        match self {
            LoopAttempt::Declined => None,
            LoopAttempt::At(next) => Some(Resumed::At(r, next, Carried::script(cx))),
            LoopAttempt::Leave(next) => Some(Resumed::Exit(next)),
            LoopAttempt::Resumed(resumed) => Some(resumed),
            LoopAttempt::Carry(registers, next, carried) => Some(Resumed::At(registers, next, carried)),
        }
    }
}

/// The arrival at a loop's header record `ip` while its site holds it (`loop_header_miss`): the site's turn
/// as its attempt makes it, continuing where the lane goes. `None` where the held row runs the record.
fn loop_header_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, view: Carried) -> Option<Resumed> {
    // SAFETY: a record runs this handler only while a site holds it.
    let site = unsafe { &*header_site_in_lane(ip) };
    let mut frame = LaneFrame::<ACC_NONE>::new(r, Carried::script_in(cx, view)).at_loop_edge(cx, ip, EdgeAt::Header(site));
    loop_edge_step(cx, &mut frame);
    // Nothing ran natively (`None`, `Declined`): the header record runs as the interpreter's.
    if let Some(resumed) = frame.loop_turn().and_then(|attempt| attempt.resumed(cx, r)) {
        return Some(resumed);
    }
    let held = site.header_row.get();
    // No row, or a retired site's (`RETIRED_HEADER`): no record to run.
    if held.kind() == RowKind::NONE || held.kind() == RETIRED_HEADER.kind() {
        return Some(Resumed::At(r, ip, Carried::script(cx)));
    }
    None
}

miss_projection! { @script
    /// A loop's header record while its site holds it (`loop_hold_header_in_lane`): its arrival is the
    /// site's edge (`LaneFrame::at_loop_edge`), whose staged `BackEdge` row tests the stack floor and takes
    /// the site's turn, entering the loop's native code as its backward jump does; where it enters none,
    /// the record's own handler runs.
    pub(super) fn loop_header_miss<>(cx, r, ip, i, view) chain [
        let Some(resumed) = loop_header_resumed(cx, r, ip, view), else sibling!(unsafe { &*header_site_in_lane(ip) }.header_row.get().dispatch());
        resume resumed
    ]
}
