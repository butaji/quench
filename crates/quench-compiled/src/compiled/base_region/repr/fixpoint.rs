//! The one representation fixpoint: each web starts at its entry representation, and each row's writers raise the webs
//! they define until no row moves. The u-jit's facts (`repr::Feedback`, the VM's feedback) and the closed world's facts
//! (the solver's `Proofs`, `function/reps.rs` in the AOT projection) are two instances of it over two lattices.
use quench_edge::TryJoin;
use quench_rows::spec::{Fixed, Refine};

/// The facts a fixpoint settles: each web's entry representation, and what each row's writers produce.
pub trait RepFacts {
    /// The representation each web takes.
    type Value: TryJoin;
    /// Why the facts name no representation for a web or a row.
    type Refusal: From<<Self::Value as TryJoin>::Refusal>;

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
pub fn raise<L: TryJoin>(slot: &mut Option<L>, rep: Option<L>) -> Result<bool, L::Refusal> {
    let Some(rep) = rep else { return Ok(false) };
    let joined = match slot {
        None => rep,
        Some(held) => held.clone().try_join(rep)?,
    };
    let moved = slot.as_ref() != Some(&joined);
    *slot = Some(joined);
    Ok(moved)
}

/// One round as an analysis: every row settles once over the webs it is given, and the raised webs are its facts.
struct Round<'f, F>(&'f F);

impl<F: RepFacts> Refine<(), [Option<F::Value>]> for Round<'_, F> {
    type Refusal = F::Refusal;

    fn refine(&mut self, _: &(), reprs: &mut [Option<F::Value>]) -> Result<bool, F::Refusal> {
        let mut changed = false;
        for row in 0..self.0.rows() {
            changed |= self.0.settle(row, reprs)?;
        }
        Ok(changed)
    }
}

/// The representation of every web of `facts`, to a fixed point: each web starts at its entry.
pub fn fixpoint<F: RepFacts>(facts: &F) -> Result<Vec<Option<F::Value>>, F::Refusal> {
    let entries = (0..facts.webs()).map(|web| facts.entry(web)).collect::<Result<Vec<_>, _>>()?;
    fixpoint_from(facts, entries)
}

/// The fixed point of `facts` from `reprs`, a state no higher than it: rounds (`Round`) fold until no web rises.
pub fn fixpoint_from<F: RepFacts>(
    facts: &F,
    mut reprs: Vec<Option<F::Value>>,
) -> Result<Vec<Option<F::Value>>, F::Refusal> {
    Fixed(Round(facts)).refine(&(), reprs.as_mut_slice())?;
    Ok(reprs)
}
