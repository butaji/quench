//! QuenchCode's one pass before compiling, shared by the bytecode compiler and the native printer:
//! `(assoc t k v)` and `(conj l v)` update by value, in place where the value is unique
//! (`unique.rs`), and variadic `+` and `*` fold to binary ones (`nary.rs`). Every other form is
//! core QuenchCode already.

#[cfg(test)]
mod tests;
mod functions;
pub mod once;
mod nary;
mod prim_ops;
mod unique;

use crate::block::{Blocks, Ref};

/// A program's top-level forms with their table updates and variadic arithmetic lowered, then its
/// primitive calls whose primitive is an operation (`prim_ops`: each name and its op, from the
/// `defprim` rows).
pub fn expand_all(b: &mut Blocks, forms: &[Ref], prim_ops: &[(&str, &str)]) -> Vec<Ref> {
    let forms = unique::lower(b, forms);
    forms.iter().map(|&f| { let f = nary::lower(b, f); prim_ops::lower(b, f, prim_ops) }).collect()
}
