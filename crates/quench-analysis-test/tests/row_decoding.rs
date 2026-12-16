//! The wire code, row order and execution must agree on one identity.
use quench_runtime::staged::wasm_simd_lanes::SimdOperator;
use quench_runtime::staged::wasm_simd_rules::{SimdKernel, selector_of};
use quench_runtime::tier_surface::Native;

#[test]
fn native_codes_match_catalog_including_unused_codes() {
    for code in 0..=u16::MAX {
        let expected = Native::ALL.get(usize::from(code)).copied();
        assert_eq!(Native::from_code(code), expected);
        assert_eq!(Native::from_discriminant(code), expected);
        if let Some(native) = expected {
            assert_eq!(native.code(), code);
        }
    }
}

#[test]
fn simd_selector_preserves_operator_and_lane() {
    for (tag, &op) in SimdOperator::ALL.iter().enumerate() {
        let tag = u32::try_from(tag).unwrap();
        let (first, _) = SimdKernel::of(selector_of(tag, 0)).unwrap();
        for lane in 0..=u8::MAX {
            let selector = selector_of(tag, lane);
            let expected = SimdKernel::of(selector).map(|(kernel, _)| {
                assert!(std::ptr::eq(first, kernel));
                (op, lane)
            });
            assert_eq!(SimdOperator::from_selector(selector), expected);
        }
    }
    let end = u32::try_from(SimdOperator::ALL.len()).unwrap();
    assert_eq!(SimdOperator::from_selector(selector_of(end, 0)), None);
    assert_eq!(SimdOperator::from_selector(u32::MAX), None);
}

#[test]
fn a_varying_addend_composes_but_cannot_repeat_as_a_constant() {
    use quench_runtime::bytecode::{Op, Operand, WideInstruction};
    use quench_runtime::staged::Operation;
    use quench_runtime::vm::operations::{BINARY_OP_EXACT_ADD, binary_operator::Addition};

    for op in [Addition, BINARY_OP_EXACT_ADD] {
        let update = |right| {
            Operation::<u64, ()>::decode_generic(WideInstruction::new(Op::Binary, 1, 1, right, op))
                .unwrap()
        };
        for register in [1, 2] {
            assert!(update(register).additive_update().is_some());
            assert!(update(register).additive_recurrence().is_none());
        }
        let constant = Operand::constant(0).unwrap();
        assert_eq!(update(constant.0).additive_recurrence().unwrap().1, constant);
    }
}
