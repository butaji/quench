//! EXECUTION of the new core: one algebra, many instances.
//!
//! A Block (WHAT, owned by the core crate) is lowered by folding it into a [`Machine`].
//! Every execution form is an instance of that algebra, never a second lowering:
//! the Cranelift instance (crate `quench-cranelift`) serves u-jit and AOT, and AOT is
//! the same fold given closed-world facts ([`Callee::Direct`], [`Place::Static`]).
//! The algebra speaks only machine vocabulary. Representation and lifetime facts reach it
//! already projected to [`Slot`] and [`Place`], so the lowering never re-checks a fact.

mod callee;
mod machine;
mod ops;
mod slot;

pub use callee::{Callee, Raise, Signature};
pub use machine::{Machine, Target};
pub use ops::{Binary, Compare, Unary};
pub use slot::{Place, Slot};
