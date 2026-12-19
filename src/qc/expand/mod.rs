//! QuenchCode's one pass before compiling, shared by the bytecode compiler and the native printer:
//! `(assoc t k v)` and `(conj l v)` update by value, in place where the value is unique
//! (`unique.rs`), and variadic `+` and `*` fold to binary ones (`nary.rs`). Every other form is
//! core QuenchCode already.

#[cfg(test)]
mod tests;
mod functions;
mod match_form;
pub mod once;
mod nary;
mod prim_ops;
mod unique;

use crate::block::{Blocks, Ref};

/// A program's top-level forms with their table updates and variadic arithmetic lowered, then its
/// primitive calls whose primitive is an operation (`prim_ops`: each name and its op, from the
/// `defprim` rows).
pub fn expand_all(b: &mut Blocks, forms: &[Ref], prim_ops: &[(&str, &str)]) -> Vec<Ref> {
    let mut next = 0;
    let forms: Vec<Ref> = forms.iter().map(|&f| match_form::lower(b, f, &mut next)).collect();
    let forms = unique::lower(b, &forms);
    let ops = prim_ops::symbols(b, prim_ops);
    forms.iter().map(|&f| lower(b, f, &ops)).collect()
}

/// `e` with its variadic arithmetic folded (`nary`) and its primitive calls made ops
/// (`prim_ops`), in one walk; a node none of whose parts changes is itself (no copy). Quoted data
/// is left as it is.
fn lower(b: &mut Blocks, e: Ref, ops: &[(Ref, Ref)]) -> Ref {
    let Some(n) = b.list(e).map(<[Ref]>::len) else { return e };
    if b.quoted(e).is_some() {
        return e;
    }
    let mut out: Option<Vec<Ref>> = None;
    for i in 0..n {
        let item = b.list(e).expect("a node")[i];
        let new = lower(b, item, ops);
        match &mut out {
            Some(v) => v.push(new),
            None if new != item => {
                let mut v = b.list(e).expect("a node")[..i].to_vec();
                v.push(new);
                out = Some(v);
            }
            None => {}
        }
    }
    let items: &[Ref] = match &out {
        Some(v) => v,
        None => b.list(e).expect("a node"),
    };
    let op = prim_ops::op(items, ops);
    if nary::folds(b, items) || op.is_some() {
        let mut v = items.to_vec();
        if let Some(folded) = nary::fold(b, &v) {
            return folded;
        }
        v[0] = op.expect("an op");
        return b.node_of(&v);
    }
    match out {
        Some(v) => b.node_of(&v),
        None => e,
    }
}
