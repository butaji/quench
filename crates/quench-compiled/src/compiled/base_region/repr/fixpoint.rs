//! The one representation fixpoint: each web starts at its entry representation, and each row's writers raise the webs
//! they define until no row moves. The u-jit's facts (`repr::Feedback`, the VM's feedback) and the closed world's facts
//! (the solver's `Proofs`, `function/reps.rs` in the AOT projection) are two instances of it over two lattices.
use std::convert::Infallible;

use quench_runtime::typed_ir::Rep;

/// A representation lattice: the join of two values, which refuses where no one value holds both.
pub trait Lattice: Copy + PartialEq {
    /// Why two values name no one value.
    type Refusal;

    fn join(self, other: Self) -> Result<Self, Self::Refusal>;
}

impl Lattice for Rep {
    type Refusal = Infallible;

    /// The wider of the two in the `numeric_rank` order, keeping `self` on a tie.
    fn join(self, other: Self) -> Result<Self, Infallible> {
        Ok(if other.numeric_rank() > self.numeric_rank() { other } else { self })
    }
}

/// The facts a fixpoint settles: each web's entry representation, and what each row's writers produce.
pub trait RepFacts {
    /// The representation each web takes.
    type Value: Lattice;
    /// Why the facts name no representation for a web or a row.
    type Refusal: From<<Self::Value as Lattice>::Refusal>;

    /// The number of webs (registers) the representations cover.
    fn webs(&self) -> usize;
    /// The number of rows, each one writer's share of a round.
    fn rows(&self) -> usize;
    /// The representation web `web` starts with: `None` where no entry reaches it.
    fn entry(&self, web: usize) -> Result<Option<Self::Value>, Self::Refusal>;
    /// Row `row`'s share of a round: raises the webs its writers define in `reprs` (`raise`). Whether one rose.
    fn settle(&self, row: usize, reprs: &mut [Option<Self::Value>]) -> Result<bool, Self::Refusal>;
}

/// Raises `slot` to the join of what it holds and `rep` (`None` raises nothing). Whether it rose.
pub fn raise<L: Lattice>(slot: &mut Option<L>, rep: Option<L>) -> Result<bool, L::Refusal> {
    let Some(rep) = rep else { return Ok(false) };
    let joined = match *slot {
        None => rep,
        Some(held) => held.join(rep)?,
    };
    let moved = *slot != Some(joined);
    *slot = Some(joined);
    Ok(moved)
}

/// The representation of every web of `facts`, to a fixed point: each web starts at its entry, then rows settle until
/// none rises.
pub fn fixpoint<F: RepFacts>(facts: &F) -> Result<Vec<Option<F::Value>>, F::Refusal> {
    let mut reprs = (0..facts.webs()).map(|web| facts.entry(web)).collect::<Result<Vec<_>, _>>()?;
    let mut changed = true;
    while changed {
        changed = false;
        for row in 0..facts.rows() {
            changed |= facts.settle(row, &mut reprs)?;
        }
    }
    Ok(reprs)
}
