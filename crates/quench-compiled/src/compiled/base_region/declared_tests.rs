use crate::compiled_unit_tests::compiled_base_region_fixtures::*;
use crate::compiled::base_region::function::ClassProto;
use crate::compiled::declared_checks::{
        ARRAY, BASE_TESTED, EntryCheck, OBJECT_PLAIN, STRING, entry_checks,
    };
use crate::compiled::region_facts::parameter_register;
use quench_runtime::ValueType;
use quench_runtime::bytecode::{Function, Operand};
use quench_runtime::staged::value::language_typeof_index;
use quench_runtime::typed_ir::Type;
use quench_runtime::typed_ir::Rep;

use crate::compiled::base_region::declared::*;

/// The fact a declared set gives the b-jit's entry, through the shared entry check.
fn fact(declared: u16) -> Option<DeclaredFact> {
    EntryCheck::of(declared).and_then(DeclaredFact::of)
}

#[test]
fn a_declared_number_is_proved_through_its_representation() {
    assert_eq!(
        fact(language(ValueType::Number)),
        Some(DeclaredFact::Number)
    );
}

#[test]
fn tag_decided_sets_are_tested_at_entry() {
    for set in [
        language(ValueType::Boolean),
        language(ValueType::Null) | language(ValueType::Undefined),
        language(ValueType::Object),
        language(ValueType::Function),
        language(ValueType::Number) | language(ValueType::Undefined),
        ARRAY,
        OBJECT_PLAIN,
        ARRAY | OBJECT_PLAIN | language(ValueType::Undefined),
        language(ValueType::String),
        language(ValueType::String) | language(ValueType::Undefined),
    ] {
        assert_eq!(fact(set), Some(DeclaredFact::Languages(set)));
    }
}

#[test]
fn sets_a_tag_does_not_decide_get_no_check() {
    assert_eq!(fact(u16::MAX), None);
    assert_eq!(
        fact(language(ValueType::Number) | language(ValueType::BigInt)),
        None
    );
    assert_eq!(fact(language(ValueType::Symbol)), None);
    assert_eq!(fact(0), None);
}

#[test]
fn a_language_set_decides_its_truth_only_where_every_member_agrees() {
    let [null, undefined, object, function, boolean] = [
        ValueType::Null,
        ValueType::Undefined,
        ValueType::Object,
        ValueType::Function,
        ValueType::Boolean,
    ]
    .map(language);
    assert_eq!(constant_truth(null | undefined), Some(false));
    assert_eq!(constant_truth(object | function), Some(true));
    assert_eq!(constant_truth(boolean), None);
    assert_eq!(constant_truth(null | object), None);
}
