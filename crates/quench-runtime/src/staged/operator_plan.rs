//! The operator a row's words leave, decided without guest code: per operator, the ordered probes
//! that may answer it, a relation's (`relation_probes`) or a value's (`binary_probes`). The plan is a function of the operator alone, so a tier that knows the operator
//! (every compiled site) instantiates only its probes; the interpreter and the lane run the same plan
//! (`Vm::relation_without_guest`, `Vm::binary_without_guest`). A probe answers or declines; an operator
//! every probe declines is the full algorithm's, which may run guest code.

use crate::vm::operations::{
    BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, LAST_COMPARISON_OPERATOR, binary_operator,
    equality_operator,
};

/// One query of a relation's plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationProbe {
    /// Two Numbers (`operations::number_relation`).
    Numbers,
    /// `===` of any two values (`Vm::strict_equal`), which converts nothing.
    StrictEqual,
    /// A loose equality decided before any boolean or object conversion (`Vm::equal_without_conversion`,
    /// the first step of the full `==`): the primitive table, identity, nullish values, BigInts.
    LooseUnconverted,
    /// Two distinct objects, loosely unequal without conversion (`Vm::identity_equality`).
    Identity,
    /// `instanceof` by the proved constructor, else the ordinary walk.
    InstanceOf,
    /// `in` of a string key in an ordinary object (`Vm::plain_in`).
    PlainIn,
    /// Two strings by their texts (`Vm::string_relation`).
    Strings,
    /// An equality of two strings by their texts (`Vm::string_equality`): a string converts nothing and has no
    /// metamethod, so its words or its texts decide any equality.
    StringEqual,
    /// Two BigInts by their digits (`Vm::bigint_relation`).
    BigInts,
    /// Two primitives whose conversions are pure (`Vm::primitive_comparison`).
    Primitives,
    /// Value equality without implicit JS coercions (`Vm::value_equal_without_guest`).
    ValueEqual,
    /// The truth of a Number operator's result (`if (flags & MASK)`).
    NumberTruth,
}

use RelationProbe::*;

/// `strict_equal` and `value_equal` decide Numbers too, so no Numbers probe runs ahead of them.
const STRICT: &[RelationProbe] = &[StrictEqual];
const LOOSE: &[RelationProbe] = &[Numbers, LooseUnconverted, Identity];
const VALUE_EQUAL: &[RelationProbe] = &[StringEqual, ValueEqual];
const ORDERING: &[RelationProbe] = &[Numbers, Strings, BigInts, Primitives];
const INSTANCE: &[RelationProbe] = &[InstanceOf];
const MEMBERSHIP: &[RelationProbe] = &[PlainIn];
const TRUTH: &[RelationProbe] = &[NumberTruth];

/// The probes of `operator`'s relation, in the order they run.
pub fn relation_probes(operator: u32) -> &'static [RelationProbe] {
    match equality_operator(operator) {
        Some((true, _)) => STRICT,
        Some((false, _)) => LOOSE,
        None if operator == BINARY_OP_VALUE_EQUAL || operator == BINARY_OP_VALUE_NOT_EQUAL => {
            VALUE_EQUAL
        }
        None if operator <= LAST_COMPARISON_OPERATOR => ORDERING,
        None if operator == binary_operator::Instanceof => INSTANCE,
        None if operator == binary_operator::In => MEMBERSHIP,
        None => TRUTH,
    }
}

/// Whether `operator` is a relation (a comparison, `instanceof` or `in`), whose value is its decision.
pub fn is_relation(operator: u32) -> bool {
    operator <= LAST_COMPARISON_OPERATOR
        || operator == binary_operator::Instanceof
        || operator == binary_operator::In
        || operator == BINARY_OP_VALUE_EQUAL
        || operator == BINARY_OP_VALUE_NOT_EQUAL
}

/// One query of a non-relation operator's plan; each may allocate its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryProbe {
    /// `+` of a string and a string or Number (`Vm::primitive_concatenation`), as a key built as `"k" + i`.
    Concat,
    /// Immediate operands, `undefined`, `null` or a Boolean among Numbers (`Vm::immediate_binary`), as
    /// `x | 0` of a missing element.
    Immediate,
    /// `**` of two Numbers (`operations::exponentiate`).
    Exponent,
    /// Two BigInts that raise nothing (`Vm::bigint_binary_value`).
    BigInts,
}

const ADDITION: &[BinaryProbe] = &[
    BinaryProbe::Concat,
    BinaryProbe::Immediate,
    BinaryProbe::BigInts,
];
const EXPONENTIAL: &[BinaryProbe] = &[
    BinaryProbe::Immediate,
    BinaryProbe::Exponent,
    BinaryProbe::BigInts,
];
const ARITHMETIC: &[BinaryProbe] = &[BinaryProbe::Immediate, BinaryProbe::BigInts];

/// The probes of non-relation `operator`'s value, in the order they run.
pub fn binary_probes(operator: u32) -> &'static [BinaryProbe] {
    match operator {
        binary_operator::Addition => ADDITION,
        binary_operator::Exponential => EXPONENTIAL,
        _ => ARITHMETIC,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxc_ast::ast::BinaryOperator as B;

    #[test]
    fn each_operator_class_takes_its_plan() {
        assert_eq!(relation_probes(B::StrictInequality as u32), STRICT);
        assert_eq!(relation_probes(B::Equality as u32), LOOSE);
        assert_eq!(relation_probes(BINARY_OP_VALUE_EQUAL), VALUE_EQUAL);
        assert_eq!(relation_probes(BINARY_OP_VALUE_NOT_EQUAL), VALUE_EQUAL);
        assert_eq!(relation_probes(B::LessThan as u32), ORDERING);
        assert_eq!(relation_probes(B::Instanceof as u32), INSTANCE);
        assert_eq!(relation_probes(B::In as u32), MEMBERSHIP);
        assert_eq!(relation_probes(B::BitwiseAnd as u32), TRUTH);
        assert!(is_relation(B::In as u32) && !is_relation(B::Addition as u32));
        assert!(is_relation(BINARY_OP_VALUE_EQUAL) && is_relation(BINARY_OP_VALUE_NOT_EQUAL));
        assert_eq!(binary_probes(B::Addition as u32), ADDITION);
        assert_eq!(binary_probes(B::Exponential as u32), EXPONENTIAL);
        assert_eq!(binary_probes(B::Division as u32), ARITHMETIC);
    }
}
