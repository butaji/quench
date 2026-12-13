//! Case selection: the chain a `switch` compiles its cases to, `LoadName t_k, case_k;
//! JumpBinaryFalse(!==) disc, t_k -> body_k` per case, run as one step where every case names an
//! initialized `const` binding whose value strict equality compares by identity.
//!
//! Such a binding keeps its value for its realm's life, and `disc === case_k` is then the
//! identity of the two values, so the first case whose value is the discriminant's identity is
//! the case the compares select, and every compare before it fails. The registers the compares
//! load hold the same values the loads would have written.

/// Primitives of a case chain's selection (`step_case_select_of`).
#[cfg(not(stencil_build))]
pub trait CaseSelect {
    type Value: Copy;
    /// The register value every compare of the chain reads.
    fn discriminant(&self) -> Self::Value;
    /// Whether the case values were read in the running realm.
    fn values_current(&self) -> bool;
    /// Reads every case's binding in the running realm: whether each is an initialized `const`
    /// binding whose value strict equality compares by identity.
    fn read_values(&mut self) -> bool;
    /// The first case whose value is `value`'s identity; the case count for none.
    fn first_identical(&self, value: Self::Value) -> usize;
    /// Writes the values the loads of the cases through `case` (all of them for none) load.
    fn load_through(&mut self, case: usize);
}

/// Selects a case chain's case: the first case whose value is the discriminant, or the case
/// count where none is, with the values the chain's loads would have loaded through it. `None`
/// where a case binding is no identity-compared `const` in the running realm: the chain's
/// records run.
#[cfg(not(stencil_build))]
#[inline]
pub fn step_case_select_of<S: CaseSelect>(stage: &mut S) -> Option<usize> {
    if !stage.values_current() && !stage.read_values() {
        return None;
    }
    let case = stage.first_identical(stage.discriminant());
    stage.load_through(case);
    Some(case)
}
