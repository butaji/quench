//! The private-name records past their rows (`protocol_family::PRIVATE`), made in place: a private
//! field's definition, a private method's brand and a private member's check run no guest code, so
//! the lane makes each with the VM's own rule, and only one that raises takes the general step.
use super::*;

script_handler! {
    /// `DefinePrivateField`: the field `#atom` of the class home in register `c` defined on the
    /// target in register `b` with the value in register `a` (`Vm::defined_private_field`). A target
    /// that refuses it raises in the general step.
    #[inline(never)]
    pub(crate) fn define_private_field_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let value = r.get(i.a & quench_runtime::bytecode::REGISTER_MASK);
        if !vm.defined_private_field(r.get(i.b), r.get(i.c), i.imm(), value) {
            sibling!(general_step_in_lane, r, ip, view)
        }
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `MarkPrivateName`: the object in register `b` branded with the private method `#atom` of the
    /// class home in register `c` (`Vm::marked_private_name`). An object that refuses it raises in the
    /// general step.
    #[inline(never)]
    pub(crate) fn mark_private_name_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !vm.marked_private_name(r.get(i.b), r.get(i.c), i.imm()) {
            sibling!(general_step_in_lane, r, ip, view)
        }
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `CheckPrivate`: the object in register `a` holds the private field `#atom` under the home the
    /// running function sees (`private_miss_value`). A method's or accessor's brand, and a check that
    /// fails, are the general step's.
    #[inline(never)]
    pub(crate) fn check_private_miss<>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let (vm, code) = unsafe { (vm(cx), &*(*cx).code) };
        let object = r.get(i.a & quench_runtime::bytecode::REGISTER_MASK);
        if lane_frame::private_miss_value(vm, code, r.env(), object, i.imm()).is_none() {
            sibling!(general_step_in_lane, r, ip, view)
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
