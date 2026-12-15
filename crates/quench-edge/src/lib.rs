//! The edge: the root of the fact algebra, and the only crate that inspects a raw value word. It depends on no other
//! workspace crate. `Fact` is sealed here and its check is crate-private, so every `Proven` in the workspace is one a
//! prover of this crate made; core crates (`quench-rows`) consume proofs and never mint them.
//!
//! The value encoding is mounted from its one source file, the same mount the stencil crate and the AOT replay make,
//! so the bits this crate tests are the bits the runtime writes.

mod engine_facts;
mod family;
mod found;
mod fact;
mod immediate;
mod kind;
mod predicate;
mod proof;
mod prove;
mod read;
mod reads;
mod site;
mod slot;
mod world;

#[allow(dead_code)]
#[path = "../../quench-runtime/src/float_layout.rs"]
mod float_layout;
#[allow(dead_code)]
#[path = "../../quench-runtime/src/staged/value_encoding.rs"]
mod encoding;

pub use family::{Family, direct_index, is_object_family};
pub use engine_facts::*;
pub use fact::{Function, Int32, Number, Object, Str};
pub use found::*;
pub use immediate::{Immediate, immediate_kind};
pub use kind::Kind;
pub use proof::{Fact, Proven};
pub use prove::{
    prove_closed_world, prove_function, prove_int32, prove_number, prove_object, prove_site, prove_string,
};
pub use read::{as_bool, is_double};
pub use reads::*;
pub use site::{ARG_SLOTS, ArgFactBits, Observed, SiteFact};
pub use slot::{SlotClass, class as slot_class, class_of, prove_slot_class};
pub use world::ClosedWorld;
