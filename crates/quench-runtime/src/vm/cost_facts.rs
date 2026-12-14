//! The online prices of the promotion rule (`quench_rows::cost::threshold`): λ = T/M, μ = T/S and p, from this
//! thread's process totals. T is the executed Ir proxy, M the resident bytes at the last GC epoch, S the startup
//! Ir, and p the share of specializations whose facts were invalidated. The totals are per thread, as the VM is.

use quench_rows::cost::{PER_MILLE, Prices};
use std::cell::RefCell;

/// λ before the first GC epoch, in Ir per resident byte: the prior the rule starts from.
pub const LAMBDA_PRIOR: u64 = 43;

/// The process totals the prices are ratios of.
#[derive(Default)]
struct Totals {
    /// T: executed Ir, each run's op at its depth's `e` (the runs the tiers count, times `e`).
    executed_ir: u64,
    /// S: Ir before the first result (or the module load's end).
    startup_ir: u64,
    /// M: live heap bytes at the last GC epoch, `None` before the first.
    resident_bytes: Option<u64>,
    specializations: u64,
    invalidations: u64,
}

thread_local! {
    static TOTALS: RefCell<Totals> = RefCell::new(Totals::default());
}

fn with<R>(read: impl FnOnce(&mut Totals) -> R) -> R {
    TOTALS.with(|totals| read(&mut totals.borrow_mut()))
}

/// Adds `ir` executed instructions to T.
pub fn note_executed(ir: u64) {
    with(|totals| totals.executed_ir = totals.executed_ir.saturating_add(ir));
}

/// Adds `ir` startup instructions to S.
pub fn note_startup(ir: u64) {
    with(|totals| totals.startup_ir = totals.startup_ir.saturating_add(ir));
}

/// A GC epoch ended with `resident_bytes` live: M is now that, and λ = T/M from here on.
pub fn note_epoch(resident_bytes: u64) {
    with(|totals| totals.resident_bytes = Some(resident_bytes));
}

/// A specialization was made: the denominator of p.
pub fn note_specialization() {
    with(|totals| totals.specializations = totals.specializations.saturating_add(1));
}

/// A fact a specialization rested on was invalidated: a count of p's numerator.
pub fn count_invalidation() {
    with(|totals| totals.invalidations = totals.invalidations.saturating_add(1));
}

/// `numerator / denominator` in per mille, 0 where the denominator is 0.
fn ratio_milli(numerator: u64, denominator: u64) -> u64 {
    match denominator {
        0 => 0,
        _ => u64::try_from(u128::from(numerator) * u128::from(PER_MILLE) / u128::from(denominator))
            .unwrap_or(u64::MAX),
    }
}

/// The prices now: λ = T/M (the prior before the first epoch), μ = T/S, and p as the invalidated share of the
/// specializations, capped at one.
pub fn prices() -> Prices {
    with(|totals| Prices {
        lambda_milli: match totals.resident_bytes.filter(|&bytes| bytes > 0) {
            Some(bytes) => ratio_milli(totals.executed_ir, bytes),
            None => LAMBDA_PRIOR * PER_MILLE,
        },
        mu_milli: ratio_milli(totals.executed_ir, totals.startup_ir),
        p_permille: ratio_milli(totals.invalidations, totals.specializations).min(PER_MILLE),
    })
}
