//! Trip counts and access bounds: how many iterations a loop's test holds for, how many an
//! affine access stays in bounds for, and the chunk a load's distance from a store allows.
use super::*;

/// Whether `value` passes the loop's test `REL bound`.
fn relation_holds(relation: NumberRelation, value: f64, bound: f64) -> bool {
    match relation {
        NumberRelation::LessThan => value < bound,
        NumberRelation::LessEqual => value <= bound,
        NumberRelation::GreaterThan => value > bound,
        NumberRelation::GreaterEqual => value >= bound,
        NumberRelation::Equal | NumberRelation::NotEqual => false,
    }
}

/// The trip count of `counter REL bound` from `start`, stepping by `step`: how many
/// iterations' tests hold before the first that fails (unbounded when the step moves the
/// counter away from failing; the accesses' bounds then limit the run).
pub(super) fn trip_count(start: f64, step: f64, relation: NumberRelation, bound: f64) -> u64 {
    if !relation_holds(relation, start, bound) {
        return 0;
    }
    let toward = matches!(
        relation,
        NumberRelation::LessThan | NumberRelation::LessEqual
    ) == (step > 0.0);
    if !toward {
        return u64::MAX;
    }
    // An estimate from the distance, then exact steps around it.
    let k = ((bound - start) / step)
        .floor()
        .clamp(0.0, TRIP_ESTIMATE_LIMIT) as u64;
    // The estimate or the one before it is the last iteration whose test holds, but for
    // rounding: test those two first, and step only past them (the compiler vectorized the
    // steps, which made every entry pay for a long walk).
    let at = |k: u64| relation_holds(relation, start + step * k as f64, bound);
    if !at(k + 1) {
        if at(k) {
            return k + 1;
        }
        if k > 0 && at(k - 1) {
            return k;
        }
    }
    trip_walk(k, at)
}

/// `trip_count`'s exact steps from the estimate `k`, where neither it nor the one before it is
/// the last iteration whose test holds (`at`).
#[cold]
#[inline(never)]
fn trip_walk(mut k: u64, at: impl Fn(u64) -> bool) -> u64 {
    while k > 0 && !at(k) {
        k -= 1;
    }
    while at(k + 1) {
        k += 1;
    }
    k + 1
}

/// The iterations an access at the affine index `first + step * k` stays below `length` for.
pub(super) fn fits(first: i64, step: i64, length: usize) -> u64 {
    let length = length as i64;
    if first < 0 || first >= length {
        0
    } else if step == 0 {
        u64::MAX
    } else if step > 0 {
        ((length - 1 - first) / step + 1) as u64
    } else {
        (first / -step + 1) as u64
    }
}

/// The most a trip-count estimate may reach: past it the estimate is the bound.
const TRIP_ESTIMATE_LIMIT: f64 = 1e15;

/// How a load-after-store dependence restricts chunking: either a maximum chunk size or
/// per-iteration carried-scalar execution (`1 <= behind < MIN_CHUNK`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hazard {
    Chunk(usize),
    CarriedScalar,
}

/// The chunking strategy for a load whose index is `distance` past a store's, both stepping by
/// `step`, the load first in the body when `load_first`; `None` on zero-distance hazards.
pub(super) fn hazard(distance: i64, step: i64, load_first: bool) -> Option<Hazard> {
    if step == 0 {
        return (distance != 0).then_some(Hazard::Chunk(CHUNK));
    }
    if distance % step != 0 {
        return Some(Hazard::Chunk(CHUNK));
    }
    // The load at iteration k reads what iteration k + distance / step stores.
    let ahead = distance / step;
    if ahead > 0 || (ahead == 0 && load_first) {
        return Some(Hazard::Chunk(CHUNK));
    }
    let behind = usize::try_from(-ahead).ok()?;
    if behind >= MIN_CHUNK {
        Some(Hazard::Chunk(behind.min(CHUNK)))
    } else if behind > 0 {
        Some(Hazard::CarriedScalar)
    } else {
        None
    }
}
