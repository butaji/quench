//! The online prices of the promotion rule (`quench_rows::cost::threshold`): λ = T/M, μ and p, from this thread's
//! process totals. T is the executed Ir (each run's ops at their depth's `e`), M the resident bytes at the last GC
//! epoch, and p the share of specializations invalidated, per dependency class. The totals are per thread, as the VM is.

use quench_rows::cost::{Bytes, DependencyClass, Ir, IrPerByte, PER_MILLE, Prices};
use std::cell::RefCell;

/// λ before the first GC epoch, in Ir per resident byte: the prior the rule starts from.
pub const LAMBDA_PRIOR: u64 = 43;

/// μ before the first result, as a multiple: the prior the startup work is priced at. Compiling before the first
/// result delays it, so the compile costs this many times its execution cost. Once the first result is in, μ is 1.
pub const STARTUP_PRIOR_MU: u64 = 2;

/// The process totals the prices are ratios of.
#[derive(Default)]
struct Totals {
    /// T: executed Ir, each run's op at its depth's `e` (the runs the tiers count, times `e`).
    executed_ir: Ir,
    /// Whether the program has produced its first result (`note_startup`).
    first_result: bool,
    /// M: live heap bytes at the last GC epoch, `None` before the first.
    resident_bytes: Option<Bytes>,
    specializations: u64,
    /// The invalidations of each dependency class: the numerators of its p.
    invalidations: [u64; DependencyClass::COUNT],
}

/// Mutations go through `update`, which invalidates the quote before exposing the totals.
#[derive(Default)]
struct Ledger {
    totals: Totals,
    quote: Option<Prices>,
}

thread_local! {
    static TOTALS: RefCell<Ledger> = RefCell::new(Ledger::default());
}

fn update(write: impl FnOnce(&mut Totals)) {
    TOTALS.with(|state| {
        let mut ledger = state.borrow_mut();
        ledger.quote = None;
        write(&mut ledger.totals);
    });
}

/// Adds `ir` executed instructions to T.
pub fn note_executed(ir: Ir) {
    update(|totals| totals.executed_ir = totals.executed_ir.plus(ir));
}

/// The program produced its first result: its startup work is over, and μ is 1 from here on.
pub fn note_startup() {
    update(|totals| totals.first_result = true);
}

/// A GC epoch ended with `resident_bytes` live: M is now that, and λ = T/M from here on.
pub fn note_epoch(resident_bytes: Bytes) {
    update(|totals| totals.resident_bytes = Some(resident_bytes));
}

/// A specialization was made: the denominator of p.
pub fn note_specialization() {
    update(|totals| totals.specializations = totals.specializations.saturating_add(1));
}

/// A unit of `class` was invalidated: a count of its p's numerator.
pub fn count_invalidation(class: DependencyClass) {
    update(|totals| {
        let count = &mut totals.invalidations[class as usize];
        *count = count.saturating_add(1);
    });
}

/// `numerator / denominator` in per mille, 0 where the denominator is 0.
fn ratio_milli(numerator: u64, denominator: u64) -> u64 {
    match denominator {
        0 => 0,
        _ => u64::try_from(u128::from(numerator) * u128::from(PER_MILLE) / u128::from(denominator))
            .unwrap_or(u64::MAX),
    }
}

/// The prices now: λ = T/M (the prior before the first epoch), μ (the prior before the first result, else 1), and
/// p per class as its invalidated share of the specializations, capped at one.
pub fn prices() -> Prices {
    TOTALS.with(|state| {
        let mut ledger = state.borrow_mut();
        let Ledger { totals, quote } = &mut *ledger;
        *quote.get_or_insert_with(|| quote_for(totals))
    })
}

fn quote_for(totals: &Totals) -> Prices {
    Prices {
        lambda: totals
            .resident_bytes
            .and_then(|bytes| IrPerByte::of(totals.executed_ir, bytes))
            .unwrap_or(IrPerByte::measured_milli(LAMBDA_PRIOR * PER_MILLE)),
        mu_milli: match totals.first_result {
            true => PER_MILLE,
            false => STARTUP_PRIOR_MU * PER_MILLE,
        },
        p_permille: totals
            .invalidations
            .map(|count| ratio_milli(count, totals.specializations).min(PER_MILLE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_price_input_invalidates_the_cached_quote() {
        let initial = prices();
        note_epoch(Bytes::measured(100));
        assert_eq!(prices().lambda, IrPerByte::measured_milli(0));
        note_executed(Ir::measured(125));
        assert_eq!(prices().lambda, IrPerByte::measured_milli(1250));
        note_startup();
        assert_ne!(prices().mu_milli, initial.mu_milli);
        note_specialization();
        assert_eq!(prices().p_permille, [0; DependencyClass::COUNT]);
        count_invalidation(DependencyClass::Shape);
        assert_eq!(
            prices().p_permille[DependencyClass::Shape as usize],
            PER_MILLE
        );
        note_specialization();
        assert_eq!(
            prices().p_permille[DependencyClass::Shape as usize],
            PER_MILLE / 2
        );
        assert_eq!(
            prices(),
            TOTALS.with(|state| quote_for(&state.borrow().totals))
        );
    }
}
