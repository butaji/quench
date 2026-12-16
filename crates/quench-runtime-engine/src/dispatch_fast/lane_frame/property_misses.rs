//! Where a generated row's planned named read misses (`generated_row`'s `property_miss!`), by its site
//! fact `FLAG`, as data the row jumps through: the own read past its record's hint, which reads through
//! the site's cache and rebinds the hint; a held read, the site's holder entry. `this` says the read's
//! base is the activation's `this`, which picks the other-receiver forms of a held, inherited or own
//! read; it is a constant of every other site.

use super::*;

/// The handler the read of site `FLAG` in row `OP` (accumulator field `ACC`) continues at where its
/// plan misses.
const fn property_miss_of<const OP: u16, const ACC: u8, const FLAG: u8>(
    this: bool,
) -> LaneRow {
    if let Some(row) = general_miss_of::<FLAG>() {
        return row;
    }
    if let Some(row) = held_miss_of::<OP, ACC, FLAG>(this) {
        return row;
    }
    receiver_miss_of::<OP, ACC, FLAG>(this)
}

/// The `(this, other)` miss pair of site `FLAG`, resolved purely in CTFE so `property_miss_of` is
/// never monomorphized as a runtime function and untaken site arms never evaluate their `lane_row!` constants.
const fn property_miss_pair<const OP: u16, const ACC: u8, const FLAG: u8>() -> (LaneRow, LaneRow) {
    if crate::dispatch_fast::runtime_base(FLAG) {
        (
            property_miss_of::<OP, ACC, FLAG>(true),
            property_miss_of::<OP, ACC, FLAG>(false),
        )
    } else {
        let row = property_miss_of::<OP, ACC, FLAG>(crate::dispatch_fast::own_site_this(FLAG));
        (row, row)
    }
}

/// The handler a missed property read of site `FLAG` continues at.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn property_miss_dispatch<const OP: u16, const ACC: u8, const FLAG: u8>(
    i: &LaneInstruction,
) -> Handler {
    let (if_this, if_other) = const { property_miss_pair::<OP, ACC, FLAG>() };
    (if reads_this::<FLAG>(i) { if_this } else { if_other }).dispatch()
}

/// Whether the read record `i` of site `FLAG` reads the activation's `this`: a `this` site, or a
/// runtime base that names `this`.
fn reads_this<const FLAG: u8>(i: &LaneInstruction) -> bool {
    (const { crate::dispatch_fast::own_site_this(FLAG) })
        || (const { crate::dispatch_fast::runtime_base(FLAG) }
            && i.b == quench_runtime::bytecode::FieldBase::THIS.0)
}

/// The misses a general, cached or returning read takes: the reads whose site answers through the
/// general path or the site's cache.
const fn general_miss_of<const FLAG: u8>() -> Option<LaneRow> {
    // A local's read past its record's hint: the cached read of its site's tier (`local_field_miss`).
    if FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE {
        return Some(lane_row!(crate::dispatch_fast::local_field_miss));
    }
    // The general read the host path did not answer: its activation path, as `lane_get_field` made it;
    // a read the cache does not answer: the general read, which runs the getter.
    if crate::dispatch_fast::general_site(FLAG) || crate::dispatch_fast::cached_field_site(FLAG) {
        return Some(lane_row!(general_step_in_lane));
    }
    // The general read and store, which repeats the side-effect-free reads.
    if crate::dispatch_fast::sink_site(FLAG) {
        return Some(lane_row!(crate::dispatch_fast::row_get_field_sink));
    }
    if crate::dispatch_fast::entry_site(FLAG) {
        return Some(entry_miss_of::<FLAG>());
    }
    // A returning read's stale hint: the returning miss answers and moves the record on.
    if crate::dispatch_fast::returning_field_site(FLAG) {
        by_leaf!(crate::dispatch_fast::returning_leaf(FLAG), |L| return Some(
            lane_row!(crate::dispatch_fast::row_returning_field_miss::<L>; L)
        ));
    }
    // A method, accessor or missing private field: the general private read.
    if crate::dispatch_fast::private_field_site(FLAG) {
        return Some(lane_row!(get_private_field_miss));
    }
    None
}

/// An entry site's miss: the polymorphic read past its inline entries probes the hash
/// (`row_polymorphic_miss`); the hashed read takes the general read; the holder's and the inherited
/// walk's take the read that moves the record on.
const fn entry_miss_of<const FLAG: u8>() -> LaneRow {
    match FLAG {
        crate::dispatch_fast::POLYMORPHIC_SITE => lane_row!(crate::dispatch_fast::row_polymorphic_miss),
        crate::dispatch_fast::HASHED_SITE => lane_row!(general_step_in_lane),
        _ => lane_row!(crate::dispatch_fast::row_get_field_miss),
    }
}

/// The misses of a held, primitive, nested, constant, length or geometry read.
const fn held_miss_of<const OP: u16, const ACC: u8, const FLAG: u8>(this: bool) -> Option<LaneRow> {
    // A direct object's miss; the read of any other receiver's object part.
    if crate::dispatch_fast::held_site(FLAG) && !crate::dispatch_fast::held_other_site(FLAG) {
        return Some(if this {
            lane_row!(generated_row; OP, ACC, crate::dispatch_fast::HELD_OTHER_THIS, false)
        } else {
            lane_row!(generated_row; OP, ACC, crate::dispatch_fast::HELD_OTHER_REGISTER, false)
        });
    }
    // A string's and a number's read refreshes its hint; a name the view's geometry does not answer
    // (a shadowed or ordinary one) takes the general read.
    match FLAG {
        crate::dispatch_fast::STRING_SITE => return Some(lane_row!(row_get_field_string_refresh)),
        crate::dispatch_fast::NUMBER_SITE => return Some(lane_row!(row_get_field_number_refresh)),
        crate::dispatch_fast::GEOMETRY_SITE => return Some(lane_row!(general_step_in_lane)),
        // A receiver the host read does not answer: an array's or a string's length is the array row's.
        crate::dispatch_fast::TYPED_LENGTH_SITE => {
            return Some(lane_row!(
                generated_row;
                OP,
                ACC,
                crate::dispatch_fast::ARRAY_LENGTH_SITE, false
            ));
        }
        _ => {}
    }
    form_miss_of::<FLAG>()
}

/// The misses of a nested, own-constant or length read.
const fn form_miss_of<const FLAG: u8>() -> Option<LaneRow> {
    // A nested read whose hops the record does not hold (or whose steps miss): the hand read that
    // refreshes the hint from the steps' entries.
    if crate::dispatch_fast::nested_site(FLAG) {
        return Some(lane_row!(get_field_nested_miss));
    }
    // Another object, or the object was written: the site reads as its tier decides and never holds an
    // own constant again.
    if crate::dispatch_fast::own_constant_site(FLAG) {
        return Some(lane_row!(crate::dispatch_fast::refuse_own_constant_row));
    }
    // Another receiver, or a form the row does not read: the general length reads.
    if crate::dispatch_fast::length_site(FLAG) {
        return Some(lane_row!(crate::dispatch_fast::row_length_other));
    }
    None
}

/// The misses of a cell, getter, inherited, holder or own read, which refresh the record's hint for
/// the receiver it read.
const fn receiver_miss_of<const OP: u16, const ACC: u8, const FLAG: u8>(this: bool) -> LaneRow {
    // The record moves on as the site's tier decides, which rebinds the hint.
    if crate::dispatch_fast::cell_own_site(FLAG) {
        return lane_row!(row_get_field_miss);
    }
    // The getter's refresh makes the hint, or reads through the getter's activation.
    if crate::dispatch_fast::getter_site(FLAG) {
        return lane_row!(crate::dispatch_fast::getters::row_get_field_getter_refresh);
    }
    // A direct object's miss; the read of any other receiver's object part.
    if crate::dispatch_fast::inherited_site(FLAG)
        && !crate::dispatch_fast::inherited_other_site(FLAG)
    {
        return if this {
            lane_row!(generated_row; OP, ACC, crate::dispatch_fast::INHERITED_OTHER_THIS, false)
        } else {
            lane_row!(generated_row; OP, ACC, crate::dispatch_fast::INHERITED_OTHER_REGISTER, false)
        };
    }
    // The inherited chain walk (`INHERITED_WALK_SITE`) answers what the record's hint did not.
    if crate::dispatch_fast::inherited_other_site(FLAG) {
        return lane_row!(generated_row; OP, ACC, crate::dispatch_fast::INHERITED_WALK_SITE, false);
    }
    if FLAG == crate::dispatch_fast::HELD_CELL_REGISTER {
        return lane_row!(row_get_field_holder_cell_refresh);
    }
    refresh_of::<FLAG>(this)
}

/// A holder's or an own read's refresh of its hint, for a `this` base or another.
const fn refresh_of<const FLAG: u8>(this: bool) -> LaneRow {
    match (crate::dispatch_fast::held_other_site(FLAG), this) {
        (true, true) => lane_row!(row_get_field_holder_refresh::<true>; true),
        (true, false) => lane_row!(row_get_field_holder_refresh::<false>; false),
        (false, true) => lane_row!(row_get_field_own_refresh::<true>; true),
        (false, false) => lane_row!(row_get_field_own_refresh::<false>; false),
    }
}
