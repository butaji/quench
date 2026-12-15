//! Typed IR tests: shape and object joins.

use super::*;
use quench_edge::ShapeId;

#[test]
fn function_body_admission_is_not_identity_or_static_knowledge() {
    let body = Type::function_body(7);
    let other = Type::function_body(9);
    let function = Type::language(ValueType::Function);
    assert_eq!(body.body_index(), Some(7));
    assert_eq!(body.join(body), body);
    assert_eq!(body.join(other), function);
    assert_eq!(
        body.join(Type::function(Value::direct_function(7)).unwrap()),
        function
    );
    assert!(body.is_subtype(function));
    assert!(!function.is_subtype(body));
    assert!(!body.is_subtype(other));
    let fact = Fact {
        ty: body,
        representation: Representation::Tagged,
        binding: BindingTime::Location,
        proof: Proof::EntryGuard,
        projection: Projection::Exact,
    };
    assert!(fact.verify());
    assert!(
        !Fact {
            proof: Proof::CanonicalValue,
            ..fact
        }
        .verify()
    );
    assert!(
        !Fact {
            binding: BindingTime::Static,
            proof: Proof::Static,
            ..fact
        }
        .verify()
    );
}

#[test]
fn function_identities_join_without_conflating_closures_or_static_proofs() {
    let first = Type::function(Value::direct_function(7)).unwrap();
    let second = Type::function(Value::direct_function(9)).unwrap();
    let function = Type::language(ValueType::Function);
    assert_eq!(first.function_identity(), Some(Value::direct_function(7)));
    assert_eq!(first.join(first), first);
    assert_eq!(first.join(second), function);
    assert_eq!(first.join(function), function);
    assert!(first.is_subtype(function));
    assert!(!function.is_subtype(first));
    assert!(!first.is_subtype(second));
    let fact = Fact {
        ty: first,
        representation: Representation::Tagged,
        binding: BindingTime::Location,
        proof: Proof::EntryGuard,
        projection: Projection::Exact,
    };
    assert!(fact.verify());
    assert!(
        !Fact {
            binding: BindingTime::Static,
            proof: Proof::Static,
            ..fact
        }
        .verify()
    );
    assert!(Type::function(Value::integer(7)).is_none());
    assert_eq!(
        Type::immediate(Value::direct_function(7)),
        Type::ANY,
        "tag bits and source annotations cannot manufacture a function proof"
    );
}

#[test]
fn joins_do_not_turn_bigint_or_unknown_into_number() {
    let bigint = Type::language(ValueType::BigInt);
    assert!(!Type::INT32.join(bigint).is_subtype(Type::NUMBER));
    assert!(!Type::NUMBER.join(Type::ANY).is_subtype(Type::NUMBER));
    assert_eq!(Type::INT32.join(Type::NUMBER), Type::NUMBER);
    assert_eq!(Type::NEVER.join(Type::INT32), Type::INT32);
}

#[test]
fn object_shapes_survive_only_compatible_joins_and_proof_lifetimes() {
    let object = Type::language(ValueType::Object);
    let shape = Type::direct_object(ShapeId::from_raw(3));
    assert_eq!(shape.join(shape), shape);
    assert_eq!(shape.join(Type::NEVER), shape);
    assert_eq!(
        shape.join(Type::direct_object(ShapeId::from_raw(4))),
        Type::DIRECT_OBJECT_FAMILY
    );
    assert_eq!(shape.join(object), object);
    assert!(shape.is_subtype(object));
    assert!(!object.is_subtype(shape));
    assert!(!Type::direct_object(ShapeId::from_raw(4)).is_subtype(shape));
    assert_eq!(
        shape.join(Type::language(ValueType::Null)).object_shape(),
        None
    );
}

#[test]
fn object_shape_fact_lifetimes_follow_the_binding_and_proof() {
    let shape = Type::direct_object(ShapeId::from_raw(3));
    let fact = Fact {
        ty: shape,
        representation: Representation::Tagged,
        binding: BindingTime::Dynamic,
        proof: Proof::Definition,
        projection: Projection::Exact,
    };
    assert!(fact.verified().is_some());
    assert!(
        Fact {
            binding: BindingTime::Location,
            proof: Proof::EntryGuard,
            ..fact
        }
        .verified()
        .is_some()
    );
    for (binding, proof) in [
        (BindingTime::Static, Proof::Static),
        (BindingTime::Location, Proof::CanonicalValue),
    ] {
        assert!(
            Fact {
                binding,
                proof,
                ..fact
            }
            .verified()
            .is_none()
        );
    }
}

#[test]
fn nullable_shapes_preserve_only_guarded_region_facts() {
    let shape = Type::direct_object(ShapeId::from_raw(3));
    let other = Type::direct_object(ShapeId::from_raw(4));
    let null = Type::language(ValueType::Null);
    let undefined = Type::language(ValueType::Undefined);
    let nullable = shape.join(null);
    let nullish = nullable.join(undefined);
    assert_eq!(
        nullable.object_shape(),
        None,
        "null cannot authorize a record load"
    );
    assert!(!nullable.is_direct_object_family());
    assert_eq!(nullable.direct_object_part(), Some(shape));
    assert_eq!(nullish.direct_object_part(), Some(shape));
    assert_eq!(nullable.join(shape), nullable);
    assert_eq!(nullable.join(shape.join(undefined)), nullish);
    assert_eq!(nullable.join(other), Type::DIRECT_OBJECT_FAMILY.join(null));
    assert!(null.is_subtype(nullable) && shape.is_subtype(nullable));
    assert!(!undefined.is_subtype(nullable) && !other.is_subtype(nullable));
    assert!(nullable.is_subtype(nullish));
    assert!(!Type::DIRECT_OBJECT_FAMILY.is_subtype(nullable));
    assert_eq!(
        nullable.without_object_shape(),
        Type::DIRECT_OBJECT_FAMILY.join(null)
    );
    assert_eq!(SlotType::from_type(nullable), SlotType::DirectObjectOrNull);
}

#[test]
fn nullable_shape_fact_verifies_only_under_its_dynamic_binding() {
    let nullable = Type::direct_object(ShapeId::from_raw(3)).join(Type::language(ValueType::Null));
    let fact = Fact {
        ty: nullable,
        representation: Representation::Tagged,
        binding: BindingTime::Dynamic,
        proof: Proof::Definition,
        projection: Projection::Exact,
    };
    assert!(fact.verify());
    assert!(
        !Fact {
            binding: BindingTime::Static,
            proof: Proof::Static,
            ..fact
        }
        .verify()
    );
    assert!(
        !Fact {
            binding: BindingTime::Site,
            proof: Proof::CanonicalValue,
            ..fact
        }
        .verify()
    );
}

#[test]
fn nullable_shape_joins_are_lattice_laws_over_the_type_set() {
    let shape = Type::direct_object(ShapeId::from_raw(3));
    let other = Type::direct_object(ShapeId::from_raw(4));
    let null = Type::language(ValueType::Null);
    let undefined = Type::language(ValueType::Undefined);
    let nullable = shape.join(null);
    let nullish = nullable.join(undefined);
    let types = [
        Type::NEVER,
        shape,
        other,
        nullable,
        nullish,
        other.join(null),
        Type::DIRECT_OBJECT_FAMILY,
        Type::DIRECT_OBJECT_FAMILY.join(null),
        null,
        undefined,
        Type::NULLISH,
        Type::INT32,
        Type::NUMBER,
        Type::language(ValueType::Object),
        Type::ANY,
    ];
    for a in types {
        for b in types {
            let join = a.join(b);
            assert_eq!(join, b.join(a));
            assert!(a.is_subtype(join) && b.is_subtype(join));
            for c in types {
                assert_eq!(a.join(b).join(c), a.join(b.join(c)), "{a:?}, {b:?}, {c:?}");
                if a.is_subtype(c) && b.is_subtype(c) {
                    assert!(join.is_subtype(c));
                }
            }
        }
    }
}

#[test]
fn direct_object_family_is_weaker_than_shape_and_stronger_than_generic_object() {
    let family = Type::DIRECT_OBJECT_FAMILY;
    let object = Type::language(ValueType::Object);
    let shape = Type::direct_object(ShapeId::from_raw(3));
    for direct in [family, shape] {
        assert!(direct.is_direct_object_family());
        assert!(direct.is_subtype(family));
        assert!(direct.is_subtype(object));
        assert_eq!(direct.join(family), family);
        assert_eq!(family.join(direct), family);
        assert_eq!(direct.join(object), object);
    }
    assert_eq!(family.object_shape(), None);
    assert!(!family.is_subtype(shape));
    for wider in [
        object,
        Type::ANY,
        object.join(Type::language(ValueType::Null)),
    ] {
        assert!(!wider.is_direct_object_family());
        assert!(!wider.is_subtype(family));
        assert_eq!(family.join(wider), wider);
    }
}

#[test]
fn direct_object_family_fact_is_proved_by_a_dynamic_or_guarded_binding() {
    let family = Type::DIRECT_OBJECT_FAMILY;
    let fact = Fact {
        ty: family,
        representation: Representation::Tagged,
        binding: BindingTime::Dynamic,
        proof: Proof::Definition,
        projection: Projection::Exact,
    };
    assert!(fact.verified().is_some());
    assert!(
        Fact {
            binding: BindingTime::Location,
            proof: Proof::EntryGuard,
            ..fact
        }
        .verified()
        .is_some()
    );
    assert!(
        Fact {
            binding: BindingTime::Location,
            proof: Proof::CanonicalValue,
            ..fact
        }
        .verified()
        .is_none()
    );
    assert!(
        Fact {
            representation: Representation::Int32,
            ..fact
        }
        .verified()
        .is_none()
    );
}

#[test]
fn nullable_direct_object_observations_do_not_authorize_record_access() {
    let family = Type::DIRECT_OBJECT_FAMILY;
    let null = Type::language(ValueType::Null);
    let undefined = Type::language(ValueType::Undefined);
    let nullable = family.join(null);
    let nullish = family.join(Type::NULLISH);
    assert_eq!(Type::immediate(Value::direct_object(7)), family);
    assert_eq!(nullable.join(undefined), nullish);
    assert_ne!(nullable, Type::language(ValueType::Object).join(null));
    assert!(!nullable.is_direct_object_family());
    assert!(nullable.object_shape().is_none());
    assert!(!undefined.is_subtype(nullable));
    for ty in [family, null, undefined] {
        assert!(ty.is_subtype(nullish));
    }
    for value in [
        Value::direct_array(7),
        Value::direct_function(7),
        Value::integer(7),
        Value::DELETED,
    ] {
        assert!(!Type::immediate(value).is_subtype(nullish));
    }
}

#[test]
fn nullish_observation_verifies_only_under_an_entry_guard() {
    let nullish = Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH);
    let observed = Fact {
        ty: nullish,
        representation: Representation::Tagged,
        binding: BindingTime::Site,
        proof: Proof::CanonicalValue,
        projection: Projection::Exact,
    };
    assert!(observed.verified().is_none());
    assert!(
        Fact {
            proof: Proof::EntryGuard,
            ..observed
        }
        .verified()
        .is_some()
    );
    assert!(
        Fact {
            representation: Representation::Int32,
            proof: Proof::EntryGuard,
            ..observed
        }
        .verified()
        .is_none()
    );
}

#[test]
fn joins_preserve_each_semantic_input_and_never_invent_a_numeric_proof() {
    let types = semantic_join_inputs();
    for left in types {
        for right in types {
            let joined = left.join(right);
            assert_eq!(joined, right.join(left));
            for third in types {
                assert_eq!(
                    joined.join(third),
                    left.join(right.join(third)),
                    "join associativity: {left:?}, {right:?}, {third:?}"
                );
            }
            assert!(left.is_subtype(joined) && right.is_subtype(joined));
        }
    }
}

#[test]
fn join_membership_is_the_conjunction_of_its_inputs() {
    let types = semantic_join_inputs();
    for left in types {
        for right in types {
            let joined = left.join(right);
            for expected in [
                Type::INT32,
                Type::NUMBER,
                Type::language(ValueType::Object),
                Type::DIRECT_OBJECT_FAMILY,
                Type::direct_object(ShapeId::from_raw(3)),
                Type::NULLISH,
                Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH),
            ] {
                assert_eq!(
                    joined.is_subtype(expected),
                    left.is_subtype(expected) && right.is_subtype(expected)
                );
            }
        }
    }
}

/// Every type the join laws are checked over: each value class and each nullable family.
fn semantic_join_inputs() -> [Type; 20] {
    [
        Type::NEVER,
        Type::INT32,
        Type::NUMBER,
        Type::ANY,
        Type::TYPEOF_INDEX,
        Type::DIRECT_OBJECT_FAMILY,
        Type::direct_object(ShapeId::from_raw(3)),
        Type::direct_object(ShapeId::from_raw(4)),
        Type::NULLISH,
        Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null)),
        Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Undefined)),
        Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH),
        Type::language(ValueType::Undefined),
        Type::language(ValueType::Null),
        Type::language(ValueType::Boolean),
        Type::language(ValueType::String),
        Type::language(ValueType::Symbol),
        Type::language(ValueType::BigInt),
        Type::language(ValueType::Object),
        Type::language(ValueType::Function),
    ]
}

#[test]
fn integer_joins_are_commutative_idempotent_associative_and_monotone() {
    let mut types = integer_types();
    types.extend([
        Type::NEVER,
        Type::NUMBER,
        Type::ANY,
        Type::language(ValueType::String),
        Type::direct_object(ShapeId::from_raw(3)),
    ]);
    for a in &types {
        for b in &types {
            assert_eq!(a.join(*b), b.join(*a));
            assert_eq!(a.join(*a), *a);
            assert!(a.is_subtype(a.join(*b)) && b.is_subtype(a.join(*b)));
            for c in &types {
                assert_eq!(
                    a.join(*b).join(*c),
                    a.join(b.join(*c)),
                    "{a:?}, {b:?}, {c:?}"
                );
                if a.is_subtype(*b) {
                    assert!(a.join(*c).is_subtype(b.join(*c)), "{a:?} <= {b:?}, {c:?}");
                }
            }
        }
    }
}
