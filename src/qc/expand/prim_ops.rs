//! A primitive whose `defprim` KIND is an operation is that operation at its call sites: its
//! calls `(prim a b c)` become `(op a b c)`, so the inline op runs with no native call. The
//! table of such primitives is generated from the rows (`qc-macro`'s `PRIM_OPS`); the primitive
//! stays a value, through its native, wherever it is named rather than called.

use crate::block::{Blocks, Ref};

/// `e` with each call of a primitive in `table` (name, op) rewritten to its op. Quoted data, and
/// a call whose arity differs from the op's, are left as they are.
pub fn lower(b: &mut Blocks, e: Ref, table: &[(&str, &str)]) -> Ref {
    let Some(items) = b.list(e).map(<[Ref]>::to_vec) else { return e };
    if b.quoted(e).is_some() {
        return e;
    }
    let name = items.first().and_then(|&h| b.sym(h)).map(str::to_owned);
    let op = name.as_deref().and_then(|n| table.iter().find(|(p, _)| *p == n)).map(|&(_, op)| op);
    let mut out: Vec<Ref> = items.iter().map(|&i| lower(b, i, table)).collect();
    if let Some(op) = op.filter(|_| items.len() == ARITY + 1) {
        out[0] = b.symbol(op.as_bytes());
    }
    if out == items { e } else { b.node_of(&out) }
}

/// The arguments of the set op (`put!`: table, key, value).
const ARITY: usize = 3;
