//! The one executor of the new core.
//!
//! A program is a set of blocks. Each block has one entry cell in one table. Every depth of
//! the specializer (depth 0 = the interpreter rows, deeper = stencils, Cranelift) produces the
//! same thing: a [`Code`] that runs on the shared frame and returns where to go next. So a
//! transition between depths, between blocks, or into recovery is one load of a cell and one
//! indirect call, with no frame copy and no side record.
//!
//! - [`abi`]: the one calling convention ([`Code`], [`Next`], [`Exit`]).
//! - [`frame`]: the one frame layout every depth reads and writes in place.
//! - [`ledger`]: the one cost rule that decides depth per block (back pressure).
//! - [`depth`]: what a depth provides ([`Base`] never refuses; [`Depth`] may).
//! - [`memo`]: the entry table, block slots, and dependency retirement.
//! - [`run`]: the executor and its trampoline.

pub mod abi;
pub mod cont;
pub mod depth;
pub mod frame;
pub mod ledger;
pub mod memo;
pub mod run;

pub use cont::{Cont, Stacks, capture, delimit, resume, undelimit};
pub use abi::{BlockId, Code, Exit, Next, Word};
pub use depth::{Base, Built, Cost, Depth, Ladder};
pub use frame::Frame;
pub use ledger::{Decision, Ledger};
pub use memo::{Dep, EntryCell, Memo};
pub use run::{Executor, Run};
