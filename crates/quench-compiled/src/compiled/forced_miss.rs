//! The forced-deopt switch: which guard of this thread's compiles always leaves through its exit,
//! and the guards emitted since it was armed. A test arms it (`arm`); a `tier-stress` process arms
//! it from `QUENCH_DEV=force-guard=N`, so the Futamura-law differential (`quench-bench
//! --tier-differential --force-guards`) checks the same law, facts withheld, on every tier. In
//! other builds `ENABLED` is false and every guard is emitted as it is.

use std::cell::Cell;

/// Whether this build has the switch: tests and the `tier-stress` build.
pub const ENABLED: bool = cfg!(any(feature = "test-support", feature = "tier-stress"));

thread_local! {
    static STATE: Cell<(Option<usize>, usize)> = Cell::new((process_forced(), 0));
    static EXEMPT: Cell<bool> = const { Cell::new(false) };
}

/// The guard `QUENCH_DEV=force-guard=N` forces, where the build has the switch.
fn process_forced() -> Option<usize> {
    if !ENABLED {
        return None;
    }
    quench_runtime::trace::Dev::ForceGuard
        .value()
        .and_then(|guard| guard.parse().ok())
}

/// Runs `emit`, whose guards are not deopt points: they dispatch on a status the code
/// already holds, which no speculation could make fail, so they are neither counted nor forced.
pub fn exempt<T>(emit: impl FnOnce() -> T) -> T {
    if !ENABLED {
        return emit();
    }
    let outer = EXEMPT.replace(true);
    let result = emit();
    EXEMPT.set(outer);
    result
}

/// Counts guards from zero; `Some(n)` forces the nth, `None` only counts.
#[cfg(feature = "test-support")]
pub fn arm(forced: Option<usize>) {
    STATE.with(|state| state.set((forced, 0)));
}

/// Guards emitted since `arm`.
#[cfg(feature = "test-support")]
pub fn emitted() -> usize {
    STATE.with(|state| state.get().1)
}

/// Counts one guard; true when it is the forced one, which then always leaves.
pub fn next() -> bool {
    if !ENABLED || EXEMPT.get() {
        return false;
    }
    STATE.with(|state| {
        let (forced, count) = state.get();
        state.set((forced, count + 1));
        forced == Some(count)
    })
}
