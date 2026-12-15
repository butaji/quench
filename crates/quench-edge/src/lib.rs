//! The edge: the only crate that inspects a raw value word. Its `Edge` is the one implementor of
//! `quench_rows::binding::EdgeMint`, so every value fact a core crate holds was checked here.
//!
//! The value encoding is mounted from its one source file, the same mount the stencil crate and
//! the AOT replay make, so the bits this crate tests are the bits the runtime writes.

mod family;
mod fact;
mod immediate;
mod predicate;
mod prove;
mod read;

#[allow(dead_code)]
#[path = "../../quench-runtime/src/float_layout.rs"]
mod float_layout;
#[allow(dead_code)]
#[path = "../../quench-runtime/src/staged/value_encoding.rs"]
mod encoding;

pub use family::{Family, direct_index, is_object_family};
pub use fact::{Function, Int32, Number, Object, Str};
pub use immediate::{Immediate, immediate_kind};
pub use prove::{prove_function, prove_int32, prove_number, prove_object, prove_string};
pub use read::{as_bool, is_double};

use quench_rows::binding::{EdgeMint, __edge};

/// The minter: the only value of this type, and the only implementor of `__edge::Sealed` in the workspace.
#[derive(Clone, Copy, Debug)]
pub struct Edge;

impl __edge::Sealed for Edge {}
impl EdgeMint for Edge {}
