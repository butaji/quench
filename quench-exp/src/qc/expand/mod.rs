//! QuenchCode's one pass before compiling, shared by the bytecode compiler and the native printer:
//! `(pure form...)` is checked not to write and spliced in (`effects.rs`), and `(assoc t k v)` and
//! `(conj l v)` update by value, in place where the value is unique (`unique.rs`). Every other form
//! is core QuenchCode already.

pub mod effects;
#[cfg(test)]
mod tests;
mod unique;

use crate::block::{Blocks, Ref};

pub type R<T> = Result<T, String>;

/// A program's top-level forms, checked for purity and with their table updates lowered.
pub fn expand_all(b: &mut Blocks, forms: &[Ref]) -> R<Vec<Ref>> {
    let forms = effects::check(b, forms.to_vec())?;
    Ok(unique::lower(b, &forms))
}
