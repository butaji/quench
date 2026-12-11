//! Tests of the integer lane rules against the scalar lane rule.

use super::*;

const LANEWISE_BINARY_OPS: [Binary; 6] = [
    Binary::Add,
    Binary::Subtract,
    Binary::Multiply,
    Binary::And,
    Binary::Or,
    Binary::Xor,
];
const LANEWISE_SHIFT_OPS: [Binary; 3] = [
    Binary::ShiftLeft,
    Binary::ShiftRightUnsigned,
    Binary::ShiftRightSigned,
];

/// Each operator, at every lane width, on one pair of operands agrees with the scalar
/// lane rule applied lane by lane.
fn assert_operators_match_lanes(left: u128, right: u128, count: u32) {
    for width in [8, 16, 32, 64] {
        for op in LANEWISE_BINARY_OPS {
            let expected = map_lanes(left, Some(right), width, |a, b| {
                binary_lane(a, b.unwrap(), width, op)
            });
            assert_eq!(
                binary(left, right, width, op),
                expected,
                "{op:?} width {width}"
            );
        }
        for op in LANEWISE_SHIFT_OPS {
            let total_lanes = u64::from(count % width);
            let expected = map_lanes(left, None, width, |bits, _| {
                binary_lane(bits, total_lanes, width, op)
            });
            assert_eq!(
                shift(left, count, width, op),
                expected,
                "{op:?} width {width}"
            );
        }
    }
}

/// The lanewise fast paths (`Lanes`) agree with the per-lane scalar rule (`binary_lane`)
/// for every width and operator they admit.
#[test]
fn lanewise_operators_match_the_scalar_lane_rule() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..200 {
        let left = u128::from(next()) << 64 | u128::from(next());
        let right = u128::from(next()) << 64 | u128::from(next());
        let count = (next() % 200) as u32;
        assert_operators_match_lanes(left, right, count);
    }
}
