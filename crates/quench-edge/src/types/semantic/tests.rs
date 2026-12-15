//! Tests of the semantic type lattice.

use super::*;

#[test]
fn filtering_optional_objects_distributes_over_absence() {
    let null = Type::language(ValueType::Null);
    let boolean = Type::language(ValueType::Boolean);
    let object = Type::language(ValueType::Object);
    for record in [Type::DIRECT_OBJECT_FAMILY, Type::direct_object(ShapeId::from_raw(7))] {
        for absent in [Type::NEVER, null, Type::UNDEFINED, Type::NULLISH] {
            let optional = record.join(absent);
            for filter in [null, Type::UNDEFINED, Type::NULLISH, boolean, object, boolean.join(Type::NULLISH), object.join(null)] {
                let expected = record.meet(filter).join(absent.meet(filter));
                assert_eq!(optional.retain_languages(filter.kinds()), expected, "{optional:?} under {filter:?}");
                assert_eq!(optional.meet(filter), expected);
                assert_eq!(filter.meet(optional), expected);
            }
        }
    }
}

#[test]
fn optional_shapes_intersect_identity_and_absence_independently() {
    let a = Type::direct_object(ShapeId::from_raw(7));
    let b = Type::direct_object(ShapeId::from_raw(8));
    let null = Type::language(ValueType::Null);
    assert_eq!(a.join(null).meet(b.join(null)), null);
    assert_eq!(a.join(null).meet(a.join(Type::UNDEFINED)), a);
    assert_eq!(a.join(null).meet(Type::DIRECT_OBJECT_FAMILY), a);
    assert_eq!(a.join(null).meet(b.join(Type::UNDEFINED)), Type::NEVER);
}
