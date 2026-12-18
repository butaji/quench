//! A method read through a prototype hint (`Vm::holder_hint_hit`) as a staged row: a receiver
//! of one exact shape and prototype link reads the value the hint recorded. The guard word and
//! value are per-site operands; the hint's dependency on the prototype's values retires the code
//! that holds it, so the row tests no watch. The hint's site rests on the prototype's shape, which a
//! write retires at the write (`prototype_values::retire`, which the hint's record subscribes to).

/// The row is defined with the inline caches' ops (`IcOp::Held`), whose home is `ic`.
#[cfg(not(stencil_build))]
use super::ic::{Reached, holder_read};

#[cfg(not(stencil_build))]
/// The interpreter's reading of `holder_read`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_holder_read(
    record: &crate::heap::Object,
    guard: u64,
    value: crate::Value,
) -> Option<crate::Value> {
    let mut stage = super::Concrete::new();
    holder_read(
        &mut stage,
        &Reached::bare(record as *const crate::heap::Object as u64),
        guard,
        value.to_bits(),
        (),
    )
    .map(crate::Value::from_bits)
}

#[cfg(not(stencil_build))]
/// The interpreter's reading of `own_constant_read` for the object part `record`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn concrete_own_constant_read(
    record: &crate::heap::Object,
    expected: u64,
    value: crate::Value,
) -> Option<crate::Value> {
    let mut stage = super::Concrete::new();
    super::ic::own_constant_read(
        &mut stage,
        record as *const crate::heap::Object as u64,
        expected,
        value.to_bits(),
        (),
    )
    .map(crate::Value::from_bits)
}

#[cfg(test)]
#[path = "holder/tests.rs"]
mod tests;
