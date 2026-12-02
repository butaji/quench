//! Inductive and overflow facts tests: native calls.

use super::*;


fn assert_result_retired(types: Vec<Type>, ty: Type, result: usize) {
    for (register, actual) in types.into_iter().enumerate() {
        let expected = if register == result {
            Type::ANY
        } else {
            ty.without_object_shape()
        };
        assert_eq!(actual, expected, "{ty:?}, register {register}");
    }
}

fn assert_plain_or_any(types: &[Type]) {
    assert!(
        types
            .iter()
            .all(|ty| *ty == Type::ANY || *ty == Type::direct_object(7).without_object_shape())
    );
}




fn assert_summary_types_result(
    call_pc: usize,
    typed_after: impl Fn(&[ObservedRead]) -> Option<Type>,
) {
    assert_eq!(
        typed_after(&[]),
        Some(Type::ANY),
        "an untyped call's result is ANY"
    );
    let reads = [ObservedRead {
        pc: call_pc,
        ty: Type::NUMBER,
        kind: None,
    }];
    assert_eq!(
        typed_after(&reads),
        Some(Type::NUMBER),
        "the summary's result types the call's result after it"
    );
}
