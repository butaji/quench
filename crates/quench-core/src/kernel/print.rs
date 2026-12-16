//! What a depth provides. A depth is one projection of the specializer: given a block and the
//! facts it can read from the program, it builds a [`Code`] on the shared frame and ABI. The
//! base depth (the interpreter rows) builds every block; deeper depths may refuse one.

use crate::kernel::abi::{BlockId, Code};
use crate::kernel::cells::Dep;

/// The price of running a block at one depth, in the units the ledger weighs (Ir).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// One-time cost of building this code.
    pub build: u64,
    /// Cost of one run of the block at this depth.
    pub per_run: u64,
    /// Bytes this code keeps resident.
    pub bytes: u64,
}

/// A block built at one depth: its code, the facts it depends on, its cost, and its tail entry
/// (the same block in the `tail` calling convention, for native code that jumps straight to it;
/// `None` when the depth has none). Base code never has a tail entry.
#[derive(Debug)]
pub struct Built {
    pub code: Code,
    pub deps: Vec<Dep>,
    pub cost: Cost,
    pub tail: Option<*const u8>,
}

/// Depth 0. It never refuses a block, so every block always has a code to recover into.
pub trait Base<P> {
    fn build(&self, program: &P, block: BlockId) -> Built;
}

/// A deeper depth. `estimate` prices a block without building it, so the ledger can decide
/// whether building pays; `build` may still refuse (`None`), and then the block settles.
pub trait Depth<P> {
    fn estimate(&self, program: &P, block: BlockId) -> Option<Cost>;
    fn build(&self, program: &P, block: BlockId) -> Option<Built>;
}

/// The depths of one executor, shallowest first.
pub struct Ladder<P> {
    pub base: Box<dyn Base<P>>,
    pub deeper: Vec<Box<dyn Depth<P>>>,
}

impl<P> Ladder<P> {
    /// The depth after `depth` (0 = base), if there is one.
    pub fn after(&self, depth: u8) -> Option<&dyn Depth<P>> {
        self.deeper.get(usize::from(depth)).map(|d| &**d)
    }
}
