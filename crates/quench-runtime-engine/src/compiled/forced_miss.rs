//! The forced-deopt switch's state on this thread: which guard a test forces, and the guards
//! emitted since it was armed.

use std::cell::Cell;
thread_local! {
    static STATE: Cell<(Option<usize>, usize)> = const { Cell::new((None, 0)) };
    static EXEMPT: Cell<bool> = const { Cell::new(false) };
}
/// Runs `emit`, whose guards are not deopt points: they dispatch on a status the code
/// already holds, which no speculation could make fail, so they are neither counted nor forced.
pub(crate) fn exempt<T>(emit: impl FnOnce() -> T) -> T {
    let outer = EXEMPT.replace(true);
    let result = emit();
    EXEMPT.set(outer);
    result
}
/// Counts guards from zero; `Some(n)` forces the nth, `None` only counts.
pub(crate) fn arm(forced: Option<usize>) {
    STATE.with(|state| state.set((forced, 0)));
}
/// Guards emitted since `arm`.
pub(crate) fn emitted() -> usize {
    STATE.with(|state| state.get().1)
}
pub(crate) fn next() -> bool {
    if EXEMPT.get() {
        return false;
    }
    STATE.with(|state| {
        let (forced, count) = state.get();
        state.set((forced, count + 1));
        forced == Some(count)
    })
}
