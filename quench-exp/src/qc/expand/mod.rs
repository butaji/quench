//! The effect discipline's declaration: a program that declares edge functions (`(edge ...)`) has
//! its other functions checked to be core (`effects.rs`) and the declarations unwrapped. Every
//! other form is core QuenchCode already: the compiler and the native printer read it as written.

pub mod effects;

use crate::tree::Tree;

pub type R<T> = Result<T, String>;

/// A program's top-level forms, checked and unwrapped when it declares edge functions.
pub fn expand_all(forms: &[Tree]) -> R<Vec<Tree>> {
    if !forms.iter().any(|f| matches!(head(f), Some((effects::EDGE, _)))) {
        return Ok(forms.to_vec());
    }
    Ok(effects::check(forms.to_vec())?.0)
}

/// `f`'s head symbol and arguments, when it is a list headed by a symbol.
pub fn head(f: &Tree) -> Option<(&str, &[Tree])> {
    match f {
        Tree::List(items) => match items.split_first() {
            Some((Tree::Sym(h), args)) => Some((h, args)),
            _ => None,
        },
        _ => None,
    }
}
