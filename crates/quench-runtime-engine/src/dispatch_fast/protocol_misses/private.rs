//! Protocol misses of private names and defined fields (`protocol_family::PRIVATE`).

/// `DefineField`'s miss (the general step).
pub(crate) const DEFINE_FIELD: u8 = 0;
/// `DefinePrivateField`'s miss (`define_private_field_miss`).
pub(crate) const DEFINE_PRIVATE_FIELD: u8 = 1;
/// `MarkPrivateName`'s miss (`mark_private_name_miss`).
pub(crate) const MARK_PRIVATE_NAME: u8 = 2;
/// `DefinePropertyRecord`'s miss (the general step).
pub(crate) const DEFINE_PROPERTY_RECORD: u8 = 3;
/// `CheckPrivate`'s miss (`check_private_miss`).
pub(crate) const CHECK_PRIVATE: u8 = 4;
/// `CopyDataProperties`'s miss (the general step).
pub(crate) const COPY_DATA_PROPERTIES: u8 = 5;
/// `PrivateIn`'s miss (the general step).
pub(crate) const PRIVATE_IN: u8 = 6;
/// `GetField` of a private name's miss (`get_private_field_miss`).
pub(crate) const GET_PRIVATE_FIELD: u8 = 7;

use super::super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::PRIVATE | parameters })`).
pub(crate) const fn private_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        CHECK_PRIVATE => lane_row!(check_private_miss),
        MARK_PRIVATE_NAME => lane_row!(mark_private_name_miss),
        DEFINE_PRIVATE_FIELD => lane_row!(define_private_field_miss),
        _ => lane_row!(general_step_in_lane),
    }
}

script_handler! {
    /// `CheckPrivate` of the object in `a`: the brand of its name at this record (`private_brand_in_lane`), which the
    /// object carries, passes in the lane; a missing brand or scope takes the general step, which raises.
    #[inline(never)]
    pub(super) fn check_private_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let object = r.get(i.a);
        let branded = private_brand_in_lane(cx, ip, code, i.imm())
            .is_some_and(|brand| unsafe { vm(cx) }.has_private_name(object, brand));
        if branded {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// `MarkPrivateName` of the object in `b` under the home in `c` (`Vm::marked_private_name`), which brands it or
    /// writes nothing; a refused brand takes the general step, which raises.
    #[inline(never)]
    pub(super) fn mark_private_name_miss<>(cx, r, ip, i, view) {
        if unsafe { vm(cx) }.marked_private_name(r.get(i.b), r.get(i.c), i.imm()) {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// `DefinePrivateField` of the value in `a` on the object in `b` under the home in `c`
    /// (`Vm::defined_private_field`), which defines it or writes nothing; a refused definition takes the general
    /// step, which raises.
    #[inline(never)]
    pub(super) fn define_private_field_miss<>(cx, r, ip, i, view) {
        if unsafe { vm(cx) }.defined_private_field(r.get(i.b), r.get(i.c), i.imm(), r.get(i.a)) {
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}
