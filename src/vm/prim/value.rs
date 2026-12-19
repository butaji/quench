//! Value prims: the option a guard over an option already holds (the rest are generated, `qc_prims!`).

/// An option as it is: the guard over a value that is already an option.
#[inline(always)]
pub(crate) fn some<T>(o: Option<T>) -> Option<T> {
    o
}

