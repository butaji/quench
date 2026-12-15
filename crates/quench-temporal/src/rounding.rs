use crate::RoundingMode;
use crate::units::ROUNDING_TIE_FACTOR;

/// Rounds `value` to a multiple of a positive `quantum` using Temporal's
/// rounding modes, returning the rounded quotient.
///
/// Callers validate the quantum as part of option processing before invoking
/// this pure arithmetic operation.
pub fn round_temporal_nanoseconds(value: i128, quantum: i128, mode: RoundingMode) -> i128 {
    let quotient = value / quantum;
    let remainder = value % quantum;
    if remainder == 0 {
        return quotient;
    }
    let sign = value.signum();
    let distance = remainder.abs();
    let tie = distance * ROUNDING_TIE_FACTOR == quantum;
    let above_tie = distance * ROUNDING_TIE_FACTOR > quantum;
    let adjust = adjusts(mode, sign, quotient, above_tie, tie);
    quotient + if adjust { sign } else { 0 }
}

/// Whether the quotient moves one step away from zero.
fn adjusts(mode: RoundingMode, sign: i128, quotient: i128, above_tie: bool, tie: bool) -> bool {
    let half = |tie_break: TieBreak| above_tie || tie_break.adjusts_tie(tie, sign, quotient);
    match mode {
        RoundingMode::Trunc => false,
        RoundingMode::Floor => sign < 0,
        RoundingMode::Ceil => sign > 0,
        RoundingMode::Expand => true,
        RoundingMode::HalfTrunc => half(TieBreak::Toward0),
        RoundingMode::HalfExpand => half(TieBreak::Away),
        RoundingMode::HalfFloor => half(TieBreak::Floor),
        RoundingMode::HalfCeil => half(TieBreak::Ceil),
        RoundingMode::HalfEven => half(TieBreak::Even),
    }
}

/// How an exact half-way remainder is broken.
#[derive(Clone, Copy)]
enum TieBreak {
    Toward0,
    Away,
    Floor,
    Ceil,
    Even,
}

impl TieBreak {
    /// Whether this break moves an exact tie away from zero, when the remainder is one.
    fn adjusts_tie(self, tie: bool, sign: i128, quotient: i128) -> bool {
        tie && match self {
            Self::Toward0 => false,
            Self::Away => true,
            Self::Floor => sign < 0,
            Self::Ceil => sign > 0,
            Self::Even => quotient % ROUNDING_TIE_FACTOR != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::round_temporal_nanoseconds;
    use crate::RoundingMode;

    #[test]
    fn rounding_modes_define_positive_and_negative_ties() {
        use RoundingMode::*;
        let cases = [
            (Trunc, 0, 0),
            (Floor, 0, -1),
            (Ceil, 1, 0),
            (Expand, 1, -1),
            (HalfTrunc, 0, 0),
            (HalfExpand, 1, -1),
            (HalfFloor, 0, -1),
            (HalfCeil, 1, 0),
            (HalfEven, 0, 0),
        ];

        for (mode, positive, negative) in cases {
            assert_eq!(round_temporal_nanoseconds(5, 10, mode), positive, "{mode:?}");
            assert_eq!(round_temporal_nanoseconds(-5, 10, mode), negative, "{mode:?}");
        }
    }

    #[test]
    fn half_even_uses_the_quotient_parity_on_both_sides_of_zero() {
        let even = RoundingMode::HalfEven;
        assert_eq!(round_temporal_nanoseconds(15, 10, even), 2);
        assert_eq!(round_temporal_nanoseconds(25, 10, even), 2);
        assert_eq!(round_temporal_nanoseconds(-15, 10, even), -2);
        assert_eq!(round_temporal_nanoseconds(-25, 10, even), -2);
    }
}
