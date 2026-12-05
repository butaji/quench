//! dispatch_fast: the comparisons a lane decides without guest code.
use super::*;
use quench_runtime::vm::operations::NumberRelation;

/// The tests the general loop decides past Number comparison without running guest code:
/// identity equality, an ordinary `instanceof`, BigInt order, and the truth of a Number
/// operator's result.
/// Out of line, so the comparison handlers keep their Number path's shape.
#[cold]
#[inline(never)]
pub(in crate::dispatch_fast) fn relation_other(
    operator: u32,
    left: Value,
    right: Value,
) -> Option<bool> {
    let vm = unsafe { vm(context_in_lane()) };
    nullish_against_number(operator, left, right).or_else(|| {
        if orders_operands(operator) {
            ordering_relation(vm, operator, left, right)
        } else {
            unordered_relation(vm, operator, left, right)
        }
    })
}

/// A nullish value is unequal to every Number under both loose and strict equality.
/// The Number/nullish pair cannot invoke conversion hooks or `document.all`; keep this
/// check in the shared cold fallback so it does not enlarge each hot comparison handler.
fn nullish_against_number(operator: u32, left: Value, right: Value) -> Option<bool> {
    let nullish_number = (left.is_null() || left.is_undefined()) && right.as_number().is_some()
        || (right.is_null() || right.is_undefined()) && left.as_number().is_some();
    (operator <= STRICT_INEQUALITY_OPERATOR && nullish_number)
        .then(|| matches!(operator, 1 | STRICT_INEQUALITY_OPERATOR))
}

/// Whether `operator` orders its operands (`<`, `<=`, `>`, `>=`). `==` and `===` share `Equal`
/// (`NumberRelation::from_operator`), which orders nothing: they take the identity and string tests.
fn orders_operands(operator: u32) -> bool {
    NumberRelation::from_operator(operator).is_some_and(|relation| {
        !matches!(relation, NumberRelation::Equal | NumberRelation::NotEqual)
    })
}

/// An ordering operator is decided by its operand pair alone: the membership, prototype and
/// identity tests never answer it.
fn ordering_relation(vm: &mut Vm, operator: u32, left: Value, right: Value) -> Option<bool> {
    vm.string_relation(operator, left, right)
        .or_else(|| vm.bigint_relation(operator, left, right))
        .or_else(|| vm.primitive_comparison(operator, left, right))
        .or_else(|| vm.number_binary(operator, left, right)?.truthiness())
}

/// The remaining pairs, past the ordering operators, that decide without guest code.
fn unordered_relation(vm: &mut Vm, operator: u32, left: Value, right: Value) -> Option<bool> {
    vm.instanceof_truthy(operator, left, right)
        .or_else(|| vm.plain_in(operator, left, right))
        .or_else(|| vm.identity_equality(operator, left, right))
        .or_else(|| vm.string_relation(operator, left, right))
        // A test of an arithmetic or bitwise result (`if (flags & MASK)`): the Number
        // operator's value, whose ToBoolean runs no guest code.
        .or_else(|| vm.bigint_relation(operator, left, right))
        // The remaining primitive pairs, whose conversions are pure: `undefined > 5`,
        // `flag == 1`, `"3" == 3`.
        .or_else(|| vm.primitive_comparison(operator, left, right))
        .or_else(|| vm.number_binary(operator, left, right)?.truthiness())
}
