//! Protocol misses of private names and defined fields (`protocol_family::PRIVATE`).

use super::super::*;

miss_table! { fn private_miss_of {
    /// `DefineField`'s miss (the general step).
    DEFINE_FIELD = 0 => lane_row!(general_step_in_lane),
    /// `DefinePrivateField`'s miss (`define_private_field_miss`).
    DEFINE_PRIVATE_FIELD = 1 => lane_row!(define_private_field_miss),
    /// `MarkPrivateName`'s miss (`mark_private_name_miss`).
    MARK_PRIVATE_NAME = 2 => lane_row!(mark_private_name_miss),
    /// `DefinePropertyRecord`'s miss (the general step).
    DEFINE_PROPERTY_RECORD = 3 => lane_row!(general_step_in_lane),
    /// `CheckPrivate`'s miss (`check_private_miss`).
    CHECK_PRIVATE = 4 => lane_row!(check_private_miss),
    /// `CopyDataProperties`'s miss (the general step).
    COPY_DATA_PROPERTIES = 5 => lane_row!(general_step_in_lane),
    /// `PrivateIn`'s miss (the general step).
    PRIVATE_IN = 6 => lane_row!(general_step_in_lane),
    /// `GetField` of a private name's miss (`get_private_field_miss`).
    GET_PRIVATE_FIELD = 7 => lane_row!(general_step_in_lane),
} }

miss_projection! {
    /// `CheckPrivate` of the object in `a`: the brand of its name at this record (`private_brand_in_lane`), which the
    /// object carries, passes in the lane; a missing brand or scope takes the general step, which raises.
    #[inline(never)]
    pub(super) fn check_private_miss<>(cx, r, ip, i, view) => {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        private_brand_in_lane(cx, ip, code, quench_runtime::bytecode::Atom::from_raw(i.imm()))
            .is_some_and(|brand| unsafe { vm(cx) }.has_private_name(r.get(Register::from_raw(i.a)), brand))
    }
}

miss_projection! {
    /// `MarkPrivateName` of the object in `b` under the home in `c` (`Vm::marked_private_name`), which brands it or
    /// writes nothing; a refused brand takes the general step, which raises.
    #[inline(never)]
    pub(super) fn mark_private_name_miss<>(cx, r, ip, i, view) => unsafe { vm(cx) }.marked_private_name(r.get(Register::from_raw(i.b)), r.get(Register::from_raw(i.c)), quench_runtime::bytecode::Atom::from_raw(i.imm()))
}

miss_projection! {
    /// `DefinePrivateField` of the value in `a` on the object in `b` under the home in `c`
    /// (`Vm::defined_private_field`), which defines it or writes nothing; a refused definition takes the general
    /// step, which raises.
    #[inline(never)]
    pub(super) fn define_private_field_miss<>(cx, r, ip, i, view) => unsafe { vm(cx) }.defined_private_field(r.get(Register::from_raw(i.b)), r.get(Register::from_raw(i.c)), quench_runtime::bytecode::Atom::from_raw(i.imm()), r.get(Register::from_raw(i.a)))
}
