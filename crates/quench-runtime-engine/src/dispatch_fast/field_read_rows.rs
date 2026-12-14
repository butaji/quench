//! Field read rows: the handlers of property reads and their refresh and miss paths.

use super::*;
use super::quickening::field_site_at;

miss_projection! {
    /// The polymorphic row's miss (`POLYMORPHIC_SITE`): a site whose entries moved to the hash
    /// takes the hashed row (`HASHED_SITE`) from now on; every other miss takes it as well, which
    /// reads the hash and misses to `lane_get_field`.
    #[inline(never)]
    pub(super) fn row_polymorphic_miss<>(cx, r, ip, i, view)
        => requicken lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HASHED_SITE), rewrite::Rule::Quicken,
            when unsafe { vm(cx) }.field_site_hashed(i.c)
}

miss_projection! {
    /// The holder read past its hint: the site's primary holder entry
    /// (`Vm::primary_record_holder_field_hit`), whose answer becomes the hint. Any other read
    /// takes the holder row (`HOLDER_SITE`).
    #[inline(never)]
    pub(super) fn row_get_field_holder_refresh<THIS: bool>(cx, r, ip, i, view)
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        => refresh Some((object, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, i.b) })
            .and_then(|object| vm.primary_record_holder_field_hit(code, object, i.c).map(|value| (object, value))),
            hold set_prototype_hint(cx, ip, |owned| vm.hold_holder_hint(owned, i.imm(), object, value, NO_CALL_LINK)),
            else sibling!(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE).dispatch())
}

miss_projection! {
    /// The generated string read (`generated_row` at `STRING_SITE`) past its hint: the site's `String.prototype` entry
    /// (`Vm::string_prototype_field_hit`), whose answer becomes the hint. Any other read
    /// takes the general step.
    #[inline(never)]
    pub(super) fn row_get_field_string_refresh<>(cx, r, ip, i, view)
        let vm = unsafe { vm(cx) };
        let base = r.get(i.b);
        => refresh Some(value) = vm.heap_reads().is_string(base).then(|| vm.string_prototype_field_hit(i.c)).flatten(),
            hold set_prototype_hint(cx, ip, |owned| vm.hold_string_hint(owned, i.imm(), value, NO_CALL_LINK))
}

miss_projection! {
    /// The own-constant row's miss (`OWN_CONSTANT_REGISTER`): another object, or the object was
    /// written. The site never holds an own constant again and reads as its tier decides.
    /// Out of line, so the row's hit path makes no call and saves no register.
    #[inline(never)]
    #[cold]
    pub(super) fn refuse_own_constant_row<>(cx, r, ip, i, view)
        let _ = unsafe { vm(cx) }.refuse_own_constant(i.c);
        => requicken own_formed_handler::<false>(None), rewrite::Rule::Widen
}

miss_projection! {
    /// The generated held read at `HELD_CELL_REGISTER` past its hint: the site's holder entry
    /// (`Vm::cell_holder_field_hit`), whose answer becomes the hint. A miss takes
    /// the holder row (`HOLDER_SITE`), which moves the record on.
    #[inline(never)]
    pub(super) fn row_get_field_holder_cell_refresh<>(cx, r, ip, i, view)
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        let base = r.get(i.b);
        => refresh Some(value) = vm.cell_holder_field_hit(code, base, i.c),
            hold set_prototype_hint(cx, ip, |owned| vm.hold_holder_hint(owned, i.imm(), base, value, NO_CALL_LINK)),
            else sibling!(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HOLDER_SITE).dispatch())
}

/// The private field row of a private name's first read; a local base reads through the general private read.
fn private_first_row(base: u16) -> LaneRow {
    single_base_handler(base,
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_THIS),
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, PRIVATE_FIELD_REGISTER),
        protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::PRIVATE | protocol_misses::private::GET_PRIVATE_FIELD as u16 }>())
}

/// A local base's first read takes the local field's row, where one fits.
fn requicken_local_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    if let Some(handler) = local_field_handler(cx, i) {
        requicken(cx, ip, handler, rewrite::Rule::Quicken);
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
    if vm.is_private_name(i.imm()) && i.b != quench_runtime::bytecode::FieldBase::NESTED {
        requicken(cx, ip, private_first_row(i.b), rewrite::Rule::Quicken);
        return;
    }
    // `name` reads take the own-field handlers: an own hit needs the receiver's exact shape
    // to hold `name` as a data slot the general read recorded, which a function's unprepared
    // `name` never is (it is no slot until `prepare_function_info_prototypes` makes it one),
    // and every miss still reaches the general read, which prepares it. `user.name` then
    // costs an own read, not the general probe.
    if vm.reads_function_info(i.imm()) && i.imm() == vm.atom.length {
        // A register's `length` is most often an array's, which no function information
        // can answer.
        let handler: LaneRow = if i.imm() == vm.atom.length
            && quench_runtime::bytecode::FieldBase(i.b).register_index().is_some()
            && i.b != quench_runtime::bytecode::FieldBase::NESTED
        {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, ARRAY_LENGTH_SITE)
        } else {
            general_handler(field_site_at(cx, ip), i.b)
        };
        requicken(cx, ip, handler, rewrite::Rule::Quicken);
        return;
    }
    // The generated own read of the form of no particular hint, which binds the lane's
    // object records on its first miss where they are not yet bound.
    let (this, register) = (own_formed_handler::<true>(None), own_formed_handler::<false>(None));
    let own = single_base_handler(i.b, this, register, lane_row!(row_get_field_miss));
    requicken(cx, ip, own, rewrite::Rule::Quicken);
}

miss_projection! {
    /// A `GetField`'s first run: a read of `name` or `length` can enter prototype lookup
    /// mode (`Vm::reads_function_info`), which only `lane_get_field`'s general probe
    /// prepares, so such a site keeps it; any other takes the own-field row (`own_formed_handler`).
    #[inline(never)]
    pub(super) fn row_get_field_first<>(cx, r, ip, i, view) chain [
        step requicken_first_read(cx, ip, i);
        general
    ]
}

/// The requicken of the `length` row's miss (`ARRAY_LENGTH_SITE`, `STRING_LENGTH_SITE`): an array in a
/// form the row does not read (`Vm::array_length_value`), then a string primitive's length
/// (`Vm::string_length`), whose site takes the string row. Any other receiver `length_read`
/// answers (an arguments object's or a user function's own `length`, a typed view's geometry)
/// takes the host read row (`TYPED_LENGTH_SITE`), a plain object's own `length` the own-field row.
fn requicken_length_other(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) {
    let vm = unsafe { vm(cx) };
    let receiver = r.get(i.b);
    if vm.array_length_value(receiver).is_some() {
        return;
    }
    if vm.string_length(receiver).is_some() {
        // A site that reads a string's length mostly reads strings, as a scan over one does.
        requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, STRING_LENGTH_SITE), rewrite::Rule::Quicken);
    } else if length_read(vm, receiver).is_some() {
        // A site that reads such a `length` mostly reads these receivers, as a loop over a typed array does.
        requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, TYPED_LENGTH_SITE), rewrite::Rule::Quicken);
    } else if vm.primary_own_field_hit(unsafe { &*(*cx).code }, receiver, i.c).is_some()
        && quench_runtime::bytecode::FieldBase(i.b).register_index().is_some()
        && i.b != quench_runtime::bytecode::FieldBase::NESTED
    {
        // A plain object's own `length` data slot (`{ length: n }`): a site that read one
        // mostly reads such objects, so it takes the own-field handler.
        requicken(cx, ip, own_formed_handler::<false>(None), rewrite::Rule::Quicken);
    }
}

miss_projection! {
    /// The generated `length` row's miss (`ARRAY_LENGTH_SITE`, `STRING_LENGTH_SITE`), whose requicken is
    /// `requicken_length_other`; the general step reads the `length`.
    #[inline(never)]
    pub(super) fn row_length_other<>(cx, r, ip, i, view) chain [
        step requicken_length_other(cx, r, ip, i);
        general
    ]
}

/// The row a field read's site tier (`field_site_tier_in_lane`) calls for, past the primitive arms
/// of `field_read_row`; `None` where the site keeps its own record.
fn tier_read_row(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, base: Option<Value>, tier: FieldSiteTier) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let at = field_site_at(cx, ip);
    match tier {
        FieldSiteTier::Nested if nested_row_site(unsafe { vm(cx) }, code, i) => Some(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_SITE)),
        FieldSiteTier::Nested => Some(protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_NESTED as u16 }>()),
        FieldSiteTier::General => Some(general_handler(at, i.b)),
        // A getter's own-field hint is the generated read (`GETTER_THIS`, `GETTER_REGISTER`); a
        // local base, which no row names, reads through the getter's activation.
        FieldSiteTier::Getter => Some(single_base_handler(
            i.b,
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GETTER_THIS),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GETTER_REGISTER),
            protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>(),
        )),
        FieldSiteTier::Polymorphic if is_single_field_base(i.b) => Some(lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, POLYMORPHIC_SITE)),
        FieldSiteTier::Polymorphic => Some(general_handler(at, i.b)),
        _ => holder_own_row(cx, ip, i, base, tier),
    }
}

/// The rows of the holder and own tiers (`tier_read_row`), which the other tiers' rows do not take.
fn holder_own_row(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, base: Option<Value>, tier: FieldSiteTier) -> Option<LaneRow> {
    let at = field_site_at(cx, ip);
    match tier {
        // A receiver outside the object records, such as a function, takes the cell lookup.
        FieldSiteTier::Holder if base.is_some_and(|object| object.direct_object_index().is_none()) => {
            Some(if quench_runtime::bytecode::FieldBase(i.b).register_index().is_some() {
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_CELL_REGISTER)
            } else {
                general_handler(at, i.b)
            })
        }
        FieldSiteTier::Holder => Some(single_base_handler(
            i.b,
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_THIS),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, HELD_SITE_REGISTER),
            general_handler(at, i.b),
        )),
        FieldSiteTier::Inherited => Some(single_base_handler(
            i.b,
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, INHERITED_THIS),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, INHERITED_REGISTER),
            general_handler(at, i.b),
        )),
        // A receiver outside the object records, such as a function, reads its own slot by the
        // receiver's layout id, which the record's hint holds (a loop header's keeps none).
        FieldSiteTier::Own if base.is_some_and(|object| object.direct_object_index().is_none()) => own_cell_row(cx, ip, i, base),
        FieldSiteTier::Own => None,
        FieldSiteTier::Nested | FieldSiteTier::General | FieldSiteTier::Getter | FieldSiteTier::Polymorphic => {
            unreachable!("`tier_read_row` takes these tiers")
        }
    }
}

/// The row a receiver outside the object records reads its own field by (`cell_own_hint`): a layout's
/// form picks the row, and a site that cached nothing yet keeps its record.
fn own_cell_row(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, base: Option<Value>) -> Option<LaneRow> {
    let at = field_site_at(cx, ip);
    match base.and_then(|object| (unsafe { vm(cx) }).cell_own_hint(object, i.c)) {
        Some((layout, slot)) if !holds_loop_site(ip) => {
            set_record_hint(cx, ip, layout, slot);
            // A tagged arena run is a fixed form: the row folds the layout's form test and the slot load.
            use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
            let form = quench_runtime::tier_surface::layouts::auxiliary(layout) & (EXTRAS_FORM | INLINE_FORM | NARROW_FORM);
            let run = form == 0;
            Some(if run {
                single_base_handler(i.b, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_RUN_THIS),
                    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_RUN_REGISTER), general_handler(at, i.b))
            } else if form == EXTRAS_FORM {
                single_base_handler(i.b, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_THIS),
                    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_EXTRAS_REGISTER), general_handler(at, i.b))
            } else {
                single_base_handler(i.b, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_OWN_THIS),
                    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CELL_OWN_REGISTER), general_handler(at, i.b))
            })
        }
        // A site that cached nothing yet (its first read, before the general read
        // below records an entry) keeps its record: the next miss decides by the entry,
        // a prototype's method (`a.includes`) the held row.
        _ if (unsafe { vm(cx) }).field_site_empty(i.c) => None,
        // A function's own field the layout does not hold: the cached read.
        _ => Some(single_base_handler(
            i.b,
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_THIS),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, CACHED_FIELD_REGISTER),
            general_handler(at, i.b),
        )),
    }
}

/// The row a field read's miss requickens its record to: a proxy's, host geometry's or primitive's
/// read first, else the site's tier row (`tier_read_row`).
fn field_read_row(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, base: Option<Value>) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let at = field_site_at(cx, ip);
    let string_base = base.is_some_and(|base| (unsafe { vm(cx) }).heap_reads().is_string(base));
    let geometry_base = base.is_some_and(|base| geometry_read_in_lane(unsafe { vm(cx) }, base, i.imm()).is_some());
    let proxy_base = base.is_some_and(|base| (unsafe { vm(cx) }).proxy_parts(base).is_some());
    let tier = field_site_tier_in_lane(unsafe { vm(cx) }, code, i);
    // A proxy's read is its `get` trap's activation on the lane (`read_get_trap`), as a getter's is.
    if proxy_base {
        return Some(protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>());
    }
    // A site that read a typed array's, DataView's, Map's or Set's geometry mostly
    // reads such views, as a loop over one does: the host read row answers it first.
    if geometry_base {
        return Some(single_base_handler(
            i.b,
            general_handler(at, i.b),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GEOMETRY_SITE),
            general_handler(at, i.b),
        ));
    }
    if let Some(row) = primitive_read_row(cx, ip, i, base, string_base) {
        return Some(row);
    }
    tier_read_row(cx, ip, i, base, tier)
}

/// The row of a read of a string or number primitive, which reads its prototype (`None`: the tier's row).
fn primitive_read_row(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, base: Option<Value>, string_base: bool) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let at = field_site_at(cx, ip);
    // A string primitive reads `String.prototype`, whatever tier its entries name,
    // where the site admits that read; any other read of one is the general read's.
    if string_base && (unsafe { vm(cx) }).string_field_site_cacheable(code, i.imm()) {
        return Some(single_base_handler(
            i.b,
            protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, STRING_SITE),
            protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_STRING as u16 }>(),
        ));
    }
    if string_base {
        return Some(general_handler(at, i.b));
    }
    // A number primitive reads `Number.prototype` where the site admits that read, as the
    // string arm does; a `this` or nested base takes the general read.
    if base.is_some_and(|base| base.as_number().is_some()) && (unsafe { vm(cx) }).number_field_site_cacheable(code, i.imm()) {
        return Some(single_base_handler(
            i.b,
            general_handler(at, i.b),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NUMBER_SITE),
            general_handler(at, i.b),
        ));
    }
    None
}

/// `row_get_field_miss`'s outcome: its record moves to the row its site calls for, and the read
/// continues where the caches answer it, else the general step. A local base's read takes the
/// general step with the script view (`Carried::script`).
fn get_field_miss_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    let base = unsafe { single_field_base_in_lane(cx, r, i.b) };
    if let Some(handler) = local_field_handler(cx, i) {
        requicken(cx, ip, handler, rewrite::Rule::Quicken);
        return general_step(cx, r, ip, Carried::script(cx));
    }
    if let Some(handler) = field_read_row(cx, ip, i, base) {
        requicken(cx, ip, handler, rewrite::Rule::Quicken);
    }
    // A read the caches answer continues in the lane; only a read they do not answer takes
    // the general step, which makes the activations beside the frame frames.
    if !i.returns_from_frame()
        && let Some(value) = unsafe { field_value_in_lane(cx, r, i) }
    {
        r.set(i.a, value);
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
