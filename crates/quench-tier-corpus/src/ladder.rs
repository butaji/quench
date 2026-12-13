//! The tier ladder's comparison rule: when one instruction count is the same as another, and when
//! a higher tier's count is above the tier below it. The gate's steps read it from here.

/// A count within this many instructions per iteration of another is the same count...
pub const SAME_COUNT: f64 = 0.5;
/// ...or within this fraction of it: ops that run library code (`parseInt`, string builders)
/// drift by an instruction or so with code layout, which is not a regression.
pub const SAME_FRACTION: f64 = 0.001;

/// The count difference that still counts as the same at `ceiling`.
pub fn tolerance(ceiling: f64) -> f64 {
    SAME_COUNT.max(ceiling * SAME_FRACTION)
}

/// Whether `count` is above `reference` (a ceiling, an allowance, the count of the tier below)
/// by more than the same-count tolerance.
pub fn above(reference: f64, count: f64) -> bool {
    count > reference + tolerance(reference)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_above_only_past_the_same_count() {
        assert!(!above(100.0, 100.4));
        assert!(above(100.0, 100.6));
        assert!(!above(10_000.0, 10_009.0));
        assert!(above(10_000.0, 10_011.0));
    }
}
