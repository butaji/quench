//! Calls and raises. The callee form is a fact: closed-world proof gives `Direct`,
//! an open world gives a `Cell` that mutation edges repatch (reactive, not guarded).

use crate::Slot;

/// What a call transfers control to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Callee<V> {
    /// Closed world proved the target: a direct call to that block's function.
    Direct(u32),
    /// The target lives in a code cell that the mutation edge repatches when its fact changes.
    Cell(u32),
    /// A runtime edge (host function), named by its edge id in the edge table.
    Edge(u32),
    /// A function address held in a value the facts could not resolve.
    Indirect(V),
}

/// Parameter and result slots of a call or a function.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Signature {
    pub params: Vec<Slot>,
    pub results: Vec<Slot>,
}

/// How a raise leaves the current function: to a handler label in the same function,
/// or out to the caller's unwind edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Raise<L> {
    Handler(L),
    Unwind,
}
