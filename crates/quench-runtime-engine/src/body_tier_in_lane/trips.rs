//! Estimate extra bytecodes per activation. A region measures trips per run directly.
//! Before a region runs, interpreter backedges share the first body's entry counter.
use std::num::NonZeroU64;

pub(super) enum Trips {
    Region(u64),
    Interpreter(u64),
}

/// Combine the interpreter samples before dividing, so even infrequently taken loops
/// contribute their share. Without a matching entry window retain the one-trip prior.
pub(super) fn work(entries: Option<NonZeroU64>, loops: impl Iterator<Item = (u64, Trips)>) -> u64 {
    let mut measured = 0_u128;
    let mut per_entry = 0_u64;
    for (span, sample) in loops {
        match sample {
            Trips::Region(mean) => per_entry = per_entry.saturating_add(span.saturating_mul(mean)),
            Trips::Interpreter(trips) if entries.is_some() => {
                measured = measured.saturating_add(u128::from(span) * u128::from(trips));
            }
            Trips::Interpreter(_) => per_entry = per_entry.saturating_add(span),
        }
    }
    let average = measured / u128::from(entries.unwrap_or(NonZeroU64::MIN).get());
    per_entry.saturating_add(u64::try_from(average).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::{NonZeroU64, Trips::*, work};

    #[test]
    fn interpreter_work_composes_before_rounding() {
        let loops = [
            (5, Interpreter(1)),
            (7, Interpreter(1)),
            (9, Interpreter(0)),
        ];
        assert_eq!(work(NonZeroU64::new(4), loops.into_iter()), 3);
    }

    #[test]
    fn native_mean_is_already_normalized() {
        let loops = [(6, Interpreter(20)), (5, Region(3))];
        assert_eq!(work(NonZeroU64::new(4), loops.into_iter()), 45);
    }

    #[test]
    fn stale_trips_do_not_price_a_new_body() {
        let loops = [(7, Interpreter(900)), (3, Region(0))];
        assert_eq!(work(None, loops.into_iter()), 7);
    }

    #[test]
    fn work_saturates_after_division() {
        let entries = NonZeroU64::new(u64::MAX);
        let loops = [(10, Interpreter(u64::MAX))];
        assert_eq!(work(entries, loops.into_iter()), 10);
        let loops = [(10, Interpreter(u64::MAX)), (2, Region(1))];
        assert_eq!(work(NonZeroU64::new(1), loops.into_iter()), u64::MAX);
    }
}
