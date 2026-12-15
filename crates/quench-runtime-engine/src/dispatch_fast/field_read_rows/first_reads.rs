//! The first run of a `GetField` site: the row its base and name take on the first read (`requicken_first_read`).
use super::*;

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
pub(super) fn requicken_first_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    if quench_runtime::bytecode::FieldBase(i.b).local_index().is_some() {
        requicken_local_read(cx, ip, i);
    } else if let Some(proof) = prove_private_first(cx, i) {
        requicken(cx, ip, private_first_row(FieldBase(i.b)), Why::quicken(proof));
    } else {
        requicken_named_first_read(cx, ip, i);
    }
}

/// The requicken of a first read of a receiver that is neither local nor private: `length` reads take
/// the length row (`length_info_row`), any other read the own-field row (`requicken_own_first_read`).
fn requicken_named_first_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    // `name` reads take the own-field handlers: an own hit needs the receiver's exact shape
    // to hold `name` as a data slot the general read recorded, which a function's unprepared
    // `name` never is (it is no slot until `prepare_function_info_prototypes` makes it one),
    // and every miss still reaches the general read, which prepares it. `user.name` then
    // costs an own read, not the general probe.
    if let Some(proof) = prove_length_info(unsafe { vm(cx) }, i) {
        // A register's `length` is most often an array's, which no function information
        // can answer.
        requicken(cx, ip, length_info_row(field_site_at(cx, ip), i), Why::quicken(proof));
        return;
    }
    requicken_own_first_read(cx, ip, i);
}

/// The requicken of a first own read: the generated own read of the form of no particular hint,
/// which binds the lane's object records on its first miss where they are not yet bound.
fn requicken_own_first_read(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    let (this, register) = (own_formed_handler::<true>(None), own_formed_handler::<false>(None));
    let own = single_base_handler(FieldBase(i.b), this, register, lane_row!(row_get_field_miss));
    if let Some(proof) = prove_own_first(unsafe { vm(cx) }, i) {
        requicken(cx, ip, own, Why::quicken(proof));
    }
}

