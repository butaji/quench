//! The cost of one expression along its two paths, structurally (`Cost`) and priced (`Pricing`).
//! The residual cost model (`cost/residual.rs`) builds spans from its constructs and the kernel
//! rows. A branch keeps the dearer path for `worst` and the cheaper for `best`, both structurally
//! and priced. The compile path prices nothing (`()`, zero-sized); the report prices (`Priced`).

use crate::cost::{Cost, PrimCost};

/// What a span carries besides its structure: nothing (the compile path), or the priced paths.
pub(super) trait Pricing: Copy + Default {
    const ZERO: Self;
    fn of_cost(c: Cost) -> Self;
    fn of_row(row: &PrimCost) -> Self;
    fn then(self, o: Self) -> Self;
}

impl Pricing for () {
    const ZERO: Self = ();

    #[inline]
    fn of_cost(_: Cost) -> Self {}

    #[inline]
    fn of_row(_: &PrimCost) -> Self {}

    #[inline]
    fn then(self, _: Self) -> Self {}
}

/// What a cost is on the time and memory axes: Ir, and the bytes it allocates. A row's is its
/// declared or measured price (`PrimCost::price`); a construct's is its structural counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Priced {
    pub ir: u64,
    pub bytes: u64,
}

impl Pricing for Priced {
    const ZERO: Self = Self { ir: 0, bytes: 0 };

    fn of_cost(c: Cost) -> Self {
        Self { ir: c.units(), bytes: c.alloc_bytes }
    }

    fn of_row(row: &PrimCost) -> Self {
        Self { ir: row.price.ir, bytes: row.price.alloc_bytes }
    }

    fn then(self, o: Self) -> Self {
        Self { ir: self.ir.saturating_add(o.ir), bytes: self.bytes.saturating_add(o.bytes) }
    }
}

/// One expression's cost along its most expensive and its cheapest path.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Span<P: Pricing> {
    pub(super) worst: Cost,
    pub(super) best: Cost,
    pub(super) worst_priced: P,
    pub(super) best_priced: P,
}

impl<P: Pricing> Span<P> {
    pub(super) const ZERO: Self = Self { worst: Cost::ZERO, best: Cost::ZERO, worst_priced: P::ZERO, best_priced: P::ZERO };

    #[inline]
    pub(super) fn of(c: Cost) -> Self {
        let priced = P::of_cost(c);
        Self { worst: c, best: c, worst_priced: priced, best_priced: priced }
    }

    /// A kernel row's span: its structure, priced by the row's price.
    #[inline]
    pub(super) fn of_row(row: PrimCost) -> Self {
        let priced = P::of_row(&row);
        Self { worst: row.counts, best: row.counts, worst_priced: priced, best_priced: priced }
    }

    /// `self` then `next`.
    #[inline]
    pub(super) fn then(self, next: Self) -> Self {
        Self {
            worst: self.worst + next.worst,
            best: self.best + next.best,
            worst_priced: self.worst_priced.then(next.worst_priced),
            best_priced: self.best_priced.then(next.best_priced),
        }
    }

    /// One of two branches: the dearer for `worst`, the cheaper for `best`.
    #[inline]
    pub(super) fn either(a: Self, b: Self) -> Self {
        let (worst, worst_priced) = if b.worst.units() > a.worst.units() { (b.worst, b.worst_priced) } else { (a.worst, a.worst_priced) };
        let (best, best_priced) = if b.best.units() < a.best.units() { (b.best, b.best_priced) } else { (a.best, a.best_priced) };
        Self { worst, best, worst_priced, best_priced }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn either_keeps_the_priced_path_of_each_chosen_branch() {
        let read = Span::<Priced>::of_row(crate::kernel::lookup_name("load").expect("load is a row").cost());
        let pure = Span::<Priced>::of_row(crate::kernel::lookup_name("+").expect("+ is a row").cost());
        let both = Span::either(read, pure);
        assert_eq!(both.worst_priced.ir, read.worst_priced.ir);
        assert_eq!(both.best_priced.ir, pure.best_priced.ir);
    }
}
