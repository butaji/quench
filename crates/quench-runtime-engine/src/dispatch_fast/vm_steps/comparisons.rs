//! The decision of a comparison that runs no guest code (`comparison_decision`), the one rule the
//! interpreter's staged frame and the lane's compare-jump check share.
use super::*;

/// The decision of `left operator right` that runs no guest code and allocates nothing: a comparison
/// of two Numbers, a strict equality (`Vm::strict_equal`), a loose one no conversion decides, `instanceof` by the remembered constructor layout
/// (`Vm::steady_instanceof`) and `in` of a string key in an ordinary object (`Vm::plain_in`);
/// `None` for any other pair, which the full algorithm decides. The one rule of the interpreter's
/// staged frame and of the lane's decide helper.
pub(crate) fn comparison_decision(
    vm: &mut Vm,
    operator: u32,
    left: Value,
    right: Value,
) -> Option<bool> {
    // Two Numbers: the Number comparison (`operations::number_relation`), which runs no guest code.
    if let Some((holds, _)) = quench_runtime::vm::operations::number_relation(operator, left, right)
    {
        return Some(holds);
    }
    match quench_runtime::vm::operations::equality_operator(operator) {
        Some((true, negated)) => Some(vm.strict_equal(left, right) != negated),
        // A loose equality no conversion decides (`Vm::identity_equality`): nullish values, two objects, one type.
        Some((false, _)) => vm.identity_equality(operator, left, right),
        None if operator == INSTANCEOF_OPERATOR => vm.steady_instanceof(left, right),
        None => vm
            .plain_in(operator, left, right)
            .or_else(|| vm.string_relation(operator, left, right)),
    }
}
