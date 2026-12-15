//! Field read rows: the handlers of property reads and their refresh and miss paths.

use super::*;
use super::field_tier_rows::single_tier_row;
use super::quickening::{FieldSite, field_site_at};
use quench_edge::LayoutId;

miss_projection! {
    /// The polymorphic row's miss (`POLYMORPHIC_SITE`): a site whose entries moved to the hash
    /// takes the hashed row (`HASHED_SITE`) from now on; every other miss takes it as well, which
    /// reads the hash and misses to `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_polymorphic_miss<>(cx, r, ip, i, view) {
        if unsafe { vm(cx) }.field_site_hashed(i.c) {
            requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HASHED_SITE));
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

miss_projection! {
    /// The holder read past its hint: the site's primary holder entry
    /// (`Vm::primary_record_holder_field_hit`), whose answer becomes the hint. Any other read
    /// takes the holder row (`HOLDER_SITE`).
    #[inline(never)]
    pub(super) fn row_get_field_holder_refresh<THIS: bool>(cx, r, ip, i, view)
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        => refresh Some((object, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, FieldBase(i.b)) })
            .and_then(|object| vm.primary_record_holder_field_hit(code, object, i.c).map(|value| (object, value))),
            hold hold_holder_answer(cx, ip, i, object, value, lane_row!(row_get_field_holder_refresh::<THIS>)),
            else sibling!(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE, false).dispatch())
}

miss_projection! {
    /// The generated string read (`generated_row` at `STRING_SITE`) past its hint: the site's `String.prototype` entry
    /// (`Vm::string_prototype_field_hit`), whose answer becomes the hint. Any other read
    /// takes the general step.
    #[inline(never)]
    pub(super) fn row_get_field_string_refresh<>(cx, r, ip, i, view)
        let vm = unsafe { vm(cx) };
        let base = r.get(Register::from_raw(i.b));
        => refresh Some(value) = vm.heap_reads().is_string(base).then(|| vm.string_prototype_field_hit(i.c)).flatten(),
            hold hold_primitive_answer(cx, ip, i, value, vm.proto.string, lane_row!(row_get_field_string_refresh), lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, STRING_SITE, false))
}

miss_projection! {
    /// The generated number read (`generated_row` at `NUMBER_SITE`) past its hint: the site's `Number.prototype` entry
    /// (`Vm::number_prototype_field_hit`), whose answer is baked into the record as a string's is. Any other read
    /// takes the general step.
    #[inline(never)]
    pub(super) fn row_get_field_number_refresh<>(cx, r, ip, i, view)
        let vm = unsafe { vm(cx) };
        let number = r.get(Register::from_raw(i.b)).as_number().is_some();
        => refresh Some(value) = number.then(|| vm.number_prototype_field_hit(i.c)).flatten(),
            hold hold_primitive_answer(cx, ip, i, value, vm.proto.number(), lane_row!(row_get_field_number_refresh), lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NUMBER_SITE, false))
}

miss_projection! {
    /// The own-constant row's miss (`OWN_CONSTANT_REGISTER`): another object, or the object was
    /// written. The site never holds an own constant again and reads as its tier decides.
    /// Out of line, so the row's hit path makes no call and saves no register.
    #[inline(never)]
    #[cold]
    pub(super) fn refuse_own_constant_row<>(cx, r, ip, i, view) {
        unsafe { vm(cx) }.refuse_own_constant(i.c);
        requicken(cx, ip, own_formed_handler::<false>(None));
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

miss_projection! {
    /// The generated held read at `HELD_CELL_REGISTER` past its hint: the site's holder entry
    /// (`Vm::cell_holder_field_hit`), whose answer becomes the hint. A miss takes
    /// the holder row (`HOLDER_SITE`), which moves the record on.
    #[inline(never)]
    pub(super) fn row_get_field_holder_cell_refresh<>(cx, r, ip, i, view)
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let base = r.get(Register::from_raw(i.b));
        => refresh Some(value) = vm.cell_holder_field_hit(code, base, i.c),
            hold hold_holder_answer(cx, ip, i, base, value, lane_row!(row_get_field_holder_cell_refresh)),
            else sibling!(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE, false).dispatch())
}

/// The private field row of a private name's first read; a local base reads through the general private read.
fn private_first_row(base: FieldBase) -> LaneRow {
    single_base_handler(base,
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_THIS, false),
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_REGISTER, false),
        protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::PRIVATE | protocol_misses::private::GET_PRIVATE_FIELD as u16 }>())
}

/// A local base's first read takes the local field's row, where one fits.
fn requicken_local_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    if let Some((handler, proof)) = prove_local_field(cx, i) {
        requicken(cx, ip, handler, Why::quicken(proof));
    }
}

/// `row_get_field_first`'s requicken: the row a `GetField`'s first run takes, by its base and name.
/// A `length` reads through the function information only where a prototype lookup mode prepares it.
fn requicken_first_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    if quench_runtime::bytecode::FieldBase(i.b).local_index().is_some() {
        requicken_local_read(cx, ip, i);
        return;
    }
    let vm = unsafe { vm(cx) };
    if let Some(proof) = prove_private_first(cx, i) {
        requicken(cx, ip, private_first_row(FieldBase(i.b)), Why::quicken(proof));
        return;
    }
    // `name` reads take the own-field handlers: an own hit needs the receiver's exact shape
    // to hold `name` as a data slot the general read recorded, which a function's unprepared
    // `name` never is (it is no slot until `prepare_function_info_prototypes` makes it one),
    // and every miss still reaches the general read, which prepares it. `user.name` then
    // costs an own read, not the general probe.
    if let Some(proof) = prove_length_info(vm, i) {
        // A register's `length` is most often an array's, which no function information
        // can answer.
        requicken(cx, ip, length_info_row(field_site_at(cx, ip), i), Why::quicken(proof));
        return;
    }
    // The generated own read of the form of no particular hint, which binds the lane's
    // object records on its first miss where they are not yet bound.
    let (this, register) = (own_formed_handler::<true>(None), own_formed_handler::<false>(None));
    let own = single_base_handler(FieldBase(i.b), this, register, lane_row!(row_get_field_miss));
    if let Some(proof) = prove_own_first(vm, i) {
        requicken(cx, ip, own, Why::quicken(proof));
    }
}

miss_projection! {
    /// A `GetField`'s first run: a read of `name` or `length` can enter prototype lookup
    /// mode (`Vm::reads_function_info`), which only `lane_get_field`'s general probe
    /// prepares, so such a site keeps it; any other takes the own-field row (`own_formed_handler`).
    #[inline(never)]
    pub(super) fn row_get_field_first<>(cx, r, ip, i, view) {
        let at = field_site_at(cx, ip);
        if quench_runtime::bytecode::FieldBase(i.b).local_index().is_some() {
            if let Some(handler) = local_field_handler(cx, i) {
                requicken(cx, ip, handler);
            }
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        let vm = unsafe { vm(cx) };
        if vm.is_private_name(i.imm()) && i.b != quench_runtime::bytecode::FieldBase::NESTED {
            // The private field row of the base; a local base reads through the general private read.
            let private: LaneRow = single_base_handler(i.b,
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_THIS),
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_REGISTER),
                protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::PRIVATE | protocol_misses::private::GET_PRIVATE_FIELD as u16 }>());
            requicken(cx, ip, private);
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        // `name` reads take the own-field handlers: an own hit needs the receiver's exact shape
        // to hold `name` as a data slot the general read recorded, which a function's unprepared
        // `name` never is (it is no slot until `prepare_function_info_prototypes` makes it one),
        // and every miss still reaches the general read, which prepares it. `user.name` then
        // costs an own read, not the general probe.
        if vm.reads_function_info(i.imm()) && i.imm() == vm.atom.length {
            requicken(cx, ip, length_info_row(at, i));
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        // The generated own read of the form of no particular hint, which binds the lane's
        // object records on its first miss where they are not yet bound.
        let (this, register) = (own_formed_handler::<true>(None), own_formed_handler::<false>(None));
        let own = single_base_handler(i.b, this, register, lane_row!(row_get_field_miss));
        requicken(cx, ip, own);
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

miss_projection! {
    /// The generated `length` row's miss (`ARRAY_LENGTH_SITE`, `STRING_LENGTH_SITE`), whose requicken is
    /// `requicken_length_other`; the general step reads the `length`.
    #[inline(never)]
    pub(super) fn row_length_other<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let receiver = r.get(i.b);
        if vm.array_length_value(receiver).is_none() {
            if vm.string_length(receiver).is_some() {
                // A site that reads a string's length mostly reads strings, as a scan over one does.
                requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, STRING_LENGTH_SITE));
            } else if length_read(vm, receiver).is_some() {
                // A site that reads such a `length` mostly reads these receivers, as a loop over a typed array does.
                requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, TYPED_LENGTH_SITE));
            } else if vm.primary_own_field_hit(unsafe { &*(*cx).code }, receiver, i.c).is_some()
                && quench_runtime::bytecode::FieldBase(i.b).register_index().is_some()
                && i.b != quench_runtime::bytecode::FieldBase::NESTED
            {
                // A plain object's own `length` data slot (`{ length: n }`): a site that read one
                // mostly reads such objects, so it takes the own-field handler.
                requicken(cx, ip, own_formed_handler::<false>(None));
            }
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// A miss of a single-entry read (the own-field row): a local base moves to its local row, a
    /// proxy, geometry or primitive base to the row of that base (`base_miss_row`), and any other
    /// record to the row of its site's tier (`tier_miss_row`); the read itself takes `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_get_field_miss<>(cx, r, ip, i, view) {
        if let Some(handler) = local_field_handler(cx, i) {
            requicken(cx, ip, handler);
            resume!(cx, general_step(cx, r, ip, Carried::script(cx)))
        }
        let at = field_site_at(cx, ip);
        let base = unsafe { single_field_base_in_lane(cx, r, i.b) };
        let tier = field_site_tier_in_lane(unsafe { vm(cx) }, unsafe { &*(*cx).code }, i);
        let handler = base_miss_row(cx, at, i, base).or_else(|| tier_miss_row(cx, ip, at, i, base, tier));
        if let Some(handler) = handler {
            requicken(cx, ip, handler);
        }
        // A read the caches answer continues in the lane; only a read they do not answer takes
        // the general step, which makes the activations beside the frame frames.
        if !i.returns_from_frame()
            && let Some(value) = unsafe { field_value_in_lane(cx, r, i) } {
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
    let at = field_site_at(cx, ip);
    let base = unsafe { single_field_base_in_lane(cx, r, FieldBase(i.b)) };
    let tier = field_site_tier_in_lane(unsafe { vm(cx) }, unsafe { &*(*cx).code }, i);
    if let Some((handler, proof)) = prove_field_miss_row(cx, ip, at, i, base, tier) {
        requicken(cx, ip, handler, Why::quicken(proof));
    }
    // A read the caches answer continues in the lane; only a read they do not answer takes
    // the general step, which makes the activations beside the frame frames.
    if !i.returns_from_frame()
        && let Some(value) = unsafe { field_value_in_lane(cx, r, i) }
    {
        r.set(Register::from_raw(i.a), value);
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    general_step(cx, r, ip, Carried::script_in(cx, view))
}

miss_projection! {
    /// A miss of a single-entry read (the own-field row): a nested record moves to `lane_get_field`, one
    /// whose site went polymorphic to `POLYMORPHIC_SITE`, one whose primary entry names a prototype
    /// holder, one with an inherited entry to the generated inherited read; the read itself takes
    /// `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_get_field_miss<>(cx, r, ip, i, view) chain [
        resume get_field_miss_resumed(cx, r, ip, i, view)
    ]
}

/// The row of a `length` read that takes function information (`reads_function_info`): a
/// register's `length` is most often an array's, which no function information can answer.
fn length_info_row(at: FieldSite, i: &LaneInstruction) -> LaneRow {
    if quench_runtime::bytecode::FieldBase(i.b).register_index().is_some()
        && i.b != quench_runtime::bytecode::FieldBase::NESTED
    {
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, ARRAY_LENGTH_SITE, false)
    } else {
        general_handler(at, FieldBase(i.b))
    }
}

/// The row of a `GetField` miss whose base is a proxy, a geometry view or a primitive, which
/// the base's own read takes; `None` for any other base, whose tier decides (`tier_miss_row`).
pub(super) fn base_miss_row(cx: *mut LaneContext, at: FieldSite, i: &LaneInstruction, base: Option<Value>) -> Option<LaneRow> {
    let geometry_base = base.is_some_and(|base| geometry_read_in_lane(unsafe { vm(cx) }, base, i.imm()).is_some());
    let proxy_base = base.is_some_and(|base| (unsafe { vm(cx) }).proxy_parts(base).is_some());
    if proxy_base {
        // A proxy's read is its `get` trap's activation on the lane (`read_get_trap`), as a getter's is.
        Some(protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>())
    } else if geometry_base {
        // A site that read a typed array's, DataView's, Map's or Set's geometry mostly reads such
        // views, as a loop over one does: the host read row answers it first.
        Some(single_base_handler(
            FieldBase(i.b),
            general_handler(at, FieldBase(i.b)),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GEOMETRY_SITE, false),
            general_handler(at, FieldBase(i.b)),
        ))
    } else {
        primitive_miss_row(cx, at, i, base)
    }
}

/// The row of a `GetField` miss whose base is a string or a number primitive: the primitive's
/// prototype read where the site admits it, else the general read. `None` for any other base.
fn primitive_miss_row(cx: *mut LaneContext, at: FieldSite, i: &LaneInstruction, base: Option<Value>) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let string_base = base.is_some_and(|base| (unsafe { vm(cx) }).heap_reads().is_string(base));
    let number_base = base.is_some_and(|base| base.as_number().is_some());
    if string_base && (unsafe { vm(cx) }).string_field_site_cacheable(code, i.imm()) {
        // A string primitive reads `String.prototype`, whatever tier its entries name, where the
        // site admits that read.
        Some(single_base_handler(
            FieldBase(i.b),
            protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
            lane_row!(row_get_field_string_refresh),
            protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
        ))
    } else if string_base {
        Some(general_handler(at, FieldBase(i.b)))
    } else if number_base && (unsafe { vm(cx) }).number_field_site_cacheable(code, i.imm()) {
        // A number primitive reads `Number.prototype` where the site admits that read, as the
        // string arm does; a `this` or nested base takes the general read.
        Some(single_base_handler(
            FieldBase(i.b),
            general_handler(at, FieldBase(i.b)),
            lane_row!(row_get_field_number_refresh),
            general_handler(at, FieldBase(i.b)),
        ))
    } else {
        None
    }
}

/// The row a single-read site of `tier` takes on a miss, for a record of base `i.b`. `cell` is the
/// base when it is a receiver outside the object records (a heap cell), which the holder and own
/// tiers read differently.
pub(super) fn tier_miss_row(
    cx: *mut LaneContext,
    ip: Ip,
    at: FieldSite,
    i: &LaneInstruction,
    base: Option<Value>,
    tier: FieldSiteTier,
) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let cell = base.filter(|object| object.direct_object_index().is_none());
    match tier {
        FieldSiteTier::Nested if nested_row_site(unsafe { vm(cx) }, code, i) => Some(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_SITE, false)),
        FieldSiteTier::Nested => Some(protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_NESTED as u16 }>()),
        FieldSiteTier::General => Some(general_handler(at, FieldBase(i.b))),
        // A getter's own-field hint is the generated read; a local base, which no row names, reads
        // through the getter's activation.
        FieldSiteTier::Getter => Some(single_tier_row(tier, FieldBase(i.b), protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>())),
        FieldSiteTier::Polymorphic | FieldSiteTier::Inherited => Some(single_tier_row(tier, FieldBase(i.b), general_handler(at, FieldBase(i.b)))),
        FieldSiteTier::Holder if cell.is_some() => Some(if quench_runtime::bytecode::FieldBase(i.b).register_index().is_some() {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_CELL_REGISTER, false)
        } else {
            general_handler(at, FieldBase(i.b))
        }),
        FieldSiteTier::Holder => Some(single_tier_row(tier, FieldBase(i.b), general_handler(at, FieldBase(i.b)))),
        FieldSiteTier::Own => cell.and_then(|object| own_cell_row(cx, ip, at, i, object)),
    }
}

/// The row of an own read of a receiver outside the object records (`cell_own_hint`): the layout's
/// own-field row, else the cached read. `None` while the site caches no entry yet.
fn own_cell_row(cx: *mut LaneContext, ip: Ip, at: FieldSite, i: &LaneInstruction, object: Value) -> Option<LaneRow> {
    let vm = unsafe { vm(cx) };
    match vm.cell_own_hint(object, i.c) {
        Some((layout, slot)) if !holds_loop_site(ip) => {
            set_record_hint(cx, ip, layout, slot);
            Some(cell_layout_row(FieldBase(i.b), layout, at))
        }
        // A site that cached nothing yet (its first read, before the general read below records an
        // entry) keeps its record: the next miss decides by the entry, a prototype's method
        // (`a.includes`) the held row.
        _ if vm.field_site_empty(i.c) => None,
        // A function's own field the layout does not hold: the cached read.
        _ => Some(single_base_handler(
            FieldBase(i.b),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_REGISTER, false),
            general_handler(at, FieldBase(i.b)),
        )),
    }
}

/// The row of a receiver whose layout `layout` holds its own slot. A tagged arena run is a fixed
/// form: its row folds the layout's form test and the slot load.
fn cell_layout_row(base: u16, layout: LayoutId, at: FieldSite) -> LaneRow {
    use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
    let form = quench_runtime::tier_surface::layouts::auxiliary(layout) & (EXTRAS_FORM | INLINE_FORM | NARROW_FORM);
    if form == 0 {
        single_base_handler(base, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_RUN_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_RUN_REGISTER, false), general_handler(at, base))
    } else if form == EXTRAS_FORM {
        single_base_handler(base, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_REGISTER, false), general_handler(at, base))
    } else {
        single_base_handler(base, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_OWN_THIS, false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_OWN_REGISTER, false), general_handler(at, base))
    }
}
