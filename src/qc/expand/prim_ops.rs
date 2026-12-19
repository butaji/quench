//! A primitive whose `defprim` KIND is an operation is that operation at its call sites: its
//! calls `(prim a b c)` become `(op a b c)`, so the inline op runs with no native call. The
//! table of such primitives is generated from the rows (`qc-macro`'s `PRIM_OPS`); the primitive
//! stays a value, through its native, wherever it is named rather than called.

use crate::block::{Blocks, Ref};

/// The arguments of the set op (`put!`: table, key, value).
pub const ARITY: usize = 3;

/// The table (name, op) as symbols of `b`: a call's head is looked up by its symbol, no text.
pub fn symbols(b: &mut Blocks, table: &[(&str, &str)]) -> Vec<(Ref, Ref)> {
    table.iter().map(|(p, op)| (b.symbol(p.as_bytes()), b.symbol(op.as_bytes()))).collect()
}

/// The op form `items` (already lowered) calls, if its head is a primitive of `table` and its
/// arity the op's.
pub fn op(items: &[Ref], table: &[(Ref, Ref)]) -> Option<Ref> {
    let head = *items.first().filter(|_| items.len() == ARITY + 1)?;
    table.iter().find(|(p, _)| *p == head).map(|&(_, op)| op)
}
