//! The operands of a decoded record, where it is the operation a fact names: tiers read a record's
//! registers, constants and lookups here, once, from the staged decode, never from its raw fields.

mod fields;
mod flow;
mod iteration;
mod numbers;
mod slots;

pub use fields::*;
pub use flow::*;
pub use iteration::*;
pub use numbers::*;
pub use slots::*;
