//! The effect discipline's declaration: a program that declares edge functions (`(edge ...)`) has
//! its other functions checked to be core (`effects.rs`) and the declarations unwrapped. Every
//! other form is core QuenchCode already: the compiler and the native printer read it as written.

pub mod effects;

use crate::block::{Blocks, Head, Ref};

pub type R<T> = Result<T, String>;

/// A program's top-level forms, checked and unwrapped when it declares edge functions.
pub fn expand_all(b: &mut Blocks, forms: &[Ref]) -> R<Vec<Ref>> {
    let declares = |&f: &Ref| b.list(f).and_then(<[Ref]>::first) == Some(&Ref::head(Head::Edge));
    if !forms.iter().any(declares) {
        return Ok(forms.to_vec());
    }
    Ok(effects::check(b, forms.to_vec())?.0)
}
