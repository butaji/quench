//! Binary64 intervals (`typed_ir::Reals`): each IEEE operation's corners bound every result, and
//! the solve carries a Number's interval through the rows that read it as a binary64.

mod common;

use common::{solved, solved_from_script};
use quench_runtime::typed_ir::{IntRange, Reals};

fn span(low: f64, high: f64) -> Reals {
    Reals::of(low).hull(Reals::of(high))
}

#[test]
fn a_sum_is_bounded_by_its_corners() {
    let sum = span(1.5, 2.5) + span(-1.0, 4.0);
    assert_eq!((sum.low, sum.high, sum.nan), (0.5, 6.5, false));
}

#[test]
fn opposite_infinities_make_nan() {
    let sum = span(0.0, f64::INFINITY) + span(f64::NEG_INFINITY, 0.0);
    assert!(sum.nan);
}

#[test]
fn a_difference_mirrors_the_subtrahend() {
    let difference = span(10.0, 20.0).subtract(span(1.0, 2.0));
    assert_eq!((difference.low, difference.high), (8.0, 19.0));
}

#[test]
fn zero_times_infinity_makes_nan_and_a_signed_factor_makes_negative_zero() {
    let product = span(-1.0, 0.0).multiply(span(1.0, f64::INFINITY));
    assert!(product.nan && product.negative_zero);
    let positive = span(2.0, 3.0).multiply(span(4.0, 5.0));
    assert_eq!(
        (
            positive.low,
            positive.high,
            positive.nan,
            positive.negative_zero
        ),
        (8.0, 15.0, false, false)
    );
}

#[test]
fn a_divisor_that_may_be_zero_makes_any_number() {
    let quotient = span(1.0, 2.0).divide(span(-1.0, 1.0));
    assert_eq!(
        (quotient.low, quotient.high),
        (f64::NEG_INFINITY, f64::INFINITY)
    );
    let exact = span(6.0, 8.0).divide(span(2.0, 2.0));
    assert_eq!((exact.low, exact.high, exact.nan), (3.0, 4.0, false));
}

#[test]
fn a_remainder_stays_within_the_dividend_and_below_the_divisor() {
    let remainder = span(0.0, 100.0).remainder(span(7.0, 7.0));
    assert_eq!(
        (remainder.low, remainder.high, remainder.nan),
        (0.0, 7.0, false)
    );
}

#[test]
fn an_integral_interval_inside_int32_is_an_int32() {
    let ints = Reals::of_ints(IntRange { min: -5, max: 9 }) + Reals::of(1.0);
    assert_eq!(ints.int32(), Some(IntRange { min: -4, max: 10 }));
    assert_eq!(span(0.5, 1.0).int32(), None);
}

#[test]
fn relations_decide_on_disjoint_intervals() {
    assert_eq!(span(1.0, 2.0).less_than(span(3.0, 4.0)), Some(true));
    assert_eq!(span(3.0, 4.0).less_than(span(1.0, 2.0)), Some(false));
    assert_eq!(span(1.0, 3.0).less_than(span(2.0, 4.0)), None);
    assert_eq!(Reals::of(f64::NAN).less_equal(span(0.0, 1.0)), Some(false));
}

#[test]
fn widening_moves_a_bound_through_its_thresholds_to_its_infinity() {
    // A growing bound stops at the next threshold first (0, then the int32 bound), so a counter
    // that a loop bounds by an int32 keeps an int32 range; past that it goes to its infinity.
    let widened = span(0.0, 2.0).widen(span(0.0, 1.0));
    assert_eq!((widened.low, widened.high), (0.0, f64::from(i32::MAX)));
    let past = span(0.0, 3.0e9).widen(span(0.0, f64::from(i32::MAX)));
    assert_eq!((past.low, past.high), (0.0, f64::INFINITY));
    let below = span(-2.0, 1.0).widen(span(-1.0, 1.0));
    assert_eq!((below.low, below.high), (f64::from(i32::MIN), 1.0));
}

#[test]
fn the_solve_bounds_a_binary64_sum_of_a_decided_int32() {
    let source =
        "function half(k) { if (k < 0 || k > 10) return 0.25; return k * 0.5; } half(3); half(-4);";
    let reals = solved_from_script(source, "half").returned.value.reals();
    assert!(
        !reals.nan && reals.low >= 0.0 && reals.high <= 5.0,
        "half returns {reals:?}"
    );
}

#[test]
fn the_solve_decides_a_binary64_comparison_on_intervals() {
    let source =
        "function pick(n) { let x = n * 0.5; if (x < 4) return 1; return 2; } pick(3); pick(5);";
    let returned = solved_from_script(source, "pick").returned;
    assert_eq!(
        returned.value.word.as_constant(),
        Some(1),
        "pick returns {returned:?}"
    );
}

#[test]
fn a_loop_sum_of_binary64s_widens_to_a_bounded_side() {
    let source = "function grow() { let s = 0.5; for (let i = 0; i < 9; i++) s = s + 0.5; return s; } grow();";
    let reals = solved(source, "grow").returned.value.reals();
    assert!(!reals.nan && reals.low >= 0.5, "grow returns {reals:?}");
}

#[test]
fn an_int32_relation_narrows_each_edge() {
    let source = "function clamp(k) { if (k < 0) return 0; if (k > 9) return 9; return k; } clamp(-50); clamp(70);";
    let returned = solved_from_script(source, "clamp").returned;
    assert_eq!(
        returned.ty.int_range(),
        Some(IntRange { min: 0, max: 9 }),
        "clamp returns {returned:?}"
    );
}

#[test]
fn a_binary64_relation_narrows_its_holding_edge() {
    let source = "function floor(x) { if (x < 1.5) return 0; return x; } floor(0.5); floor(2.5);";
    let reals = solved_from_script(source, "floor").returned.value.reals();
    assert!(
        !reals.nan && reals.low >= 0.0 && reals.high <= 2.5,
        "floor returns {reals:?}"
    );
}

#[test]
fn widening_keeps_fractions_beyond_both_int32_bounds() {
    let before = span(f64::from(i32::MIN), f64::from(i32::MAX));
    let grown = span(before.low - 0.5, before.high + 0.5);
    let widened = grown.widen(before);
    assert_eq!(widened.hull(grown), widened);
    assert_eq!(grown.widen(widened), widened);
}

#[test]
fn a_number_or_undefined_holds_a_binary64_unless_its_number_is_an_int32() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    let held = |number: &str| {
        let source = format!("function f(k) {{ var u = k > 0 ? {number} : undefined; return u; }} f(1); f(-1);");
        solved_from_script(&source, "f").returned.number_held()
    };
    assert_eq!(held("1.5"), Some(NumberHeld::MaybeNumber));
    assert_eq!(held("1"), Some(NumberHeld::Optional));
}

#[test]
fn two_absent_capable_numbers_compare_as_absent_values() {
    use quench_runtime::staged::compare::{Held, PairFact, pair_fact};
    for pair in [[Held::MaybeNumber, Held::MaybeNumber], [Held::Optional, Held::MaybeNumber]] {
        assert!(matches!(pair_fact(pair[0], pair[1], false), Some(PairFact::Absent)), "{pair:?}");
    }
    // `undefined` reads as NaN, which equals no Number: a Number pair.
    let mixed = pair_fact(Held::MaybeNumber, Held::Float64, false);
    assert!(matches!(mixed, Some(PairFact::Number(_))), "{mixed:?}");
}
