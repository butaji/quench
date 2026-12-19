//! QuenchCode's one pass before compiling, shared by the bytecode compiler and the native printer:
//! `(assoc t k v)` and `(conj l v)` update by value, in place where the value is unique
//! (`unique.rs`). Every other form is core QuenchCode already.

#[cfg(test)]
mod tests;
mod unique;

use crate::block::{Blocks, Ref};

/// A program's top-level forms with their table updates lowered.
pub fn expand_all(b: &mut Blocks, forms: &[Ref]) -> Vec<Ref> {
    unique::lower(b, forms)
}
