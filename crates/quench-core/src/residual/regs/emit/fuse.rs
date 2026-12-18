//! Tests fused into their branch. The residual is in A-normal form, so a conditional reads a
//! variable: `(let (... (c (< a b)) (v (if c x y)) ...) ...)`. When the comparison's only use is
//! the test of the next binding, it is not stored: the `if` emits it as a compare-and-branch.

use crate::term::{Store, Sym, T};

/// Whether `pairs[i]`, binding `name`, is used once: as the test of the `if` that is the next
/// binding's value, and nowhere in that `if`'s branches, the later bindings or `body`.
pub(super) fn tested_once(store: &Store, pairs: &[T], i: usize, name: Sym, body: T) -> bool {
    let Some(&next) = pairs.get(i + 1) else { return false };
    let Some(&[_, init]) = store.items(next) else { return false };
    let Some(&[head, test, ref branches @ ..]) = store.items(init) else { return false };
    let is_if = store.as_sym(head).is_some_and(|h| store.name(h) == "if");
    is_if && store.as_sym(test) == Some(name)
        && !branches.iter().any(|&t| occurs(store, t, name))
        && !pairs[i + 2..].iter().any(|&p| occurs(store, p, name))
        && !occurs(store, body, name)
}

fn occurs(store: &Store, t: T, name: Sym) -> bool {
    match store.items(t) {
        Some(items) => items.iter().any(|&u| occurs(store, u, name)),
        None => store.as_sym(t) == Some(name),
    }
}
