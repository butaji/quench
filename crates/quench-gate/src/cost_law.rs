//! The cost law: what an op or a row may cost, derived from its C twin's count. Every step that
//! judges a count reads its bound here, so a budget is never stored next to the C count it
//! follows from (one fact, the C count; the bounds derived).

/// The share of C a large op may cost beyond C itself (user rule 2026-11-21).
const PARITY_SHARE: f64 = 1.25;
/// The default mode's bound per staged row: its slope in C, and its fixed allowance (user rule, S1.17).
const ROW_SLOPE: f64 = 3.0;
const ROW_ALLOWANCE: f64 = 6.0;

/// C parity (user rule 2026-11-21: C-shaped code costs the instructions C does, slightly more):
/// `max(C + 1, 1.25 x C)`, rounded up. Every tier's budget for an op of `ops.js`.
pub fn parity(c: f64) -> f64 {
    (c + 1.0).max(PARITY_SHARE * c).ceil()
}

/// The default mode's bound per staged row (user rule, S1.17): `3 x C + 6`.
pub fn row_bound(c: f64) -> f64 {
    ROW_SLOPE * c + ROW_ALLOWANCE
}

/// Instructions per dispatched record the interpreter may add to C: the next record's handler
/// load and jump (2) and its operands' decode and register-file reads and write (4). The
/// interpreter's floor for an op is `C + records x DISPATCH`.
pub const DISPATCH: f64 = 6.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parity_is_c_plus_one_for_small_twins_and_a_quarter_more_for_large_ones() {
        assert_eq!(parity(0.0), 1.0);
        assert_eq!(parity(4.0), 5.0);
        assert_eq!(parity(146.0), 183.0);
        assert_eq!(parity(247.2), 309.0);
    }

    #[test]
    fn the_row_bound_is_three_c_plus_six() {
        assert_eq!(row_bound(0.0), 6.0);
        assert_eq!(row_bound(3.0), 15.0);
    }
}
