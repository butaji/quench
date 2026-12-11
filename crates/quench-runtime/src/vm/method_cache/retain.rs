//! Retain filters over the method cache entries: a collection drops the entries whose values died.

use super::*;

pub(super) fn retain_entries(
    heap: &crate::heap::Heap,
    entries: &mut [MethodCache],
    len: usize,
) -> usize {
    let mut retained = 0;
    for index in 0..len {
        if method_cache_live(heap, &entries[index]) {
            entries.swap(retained, index);
            retained += 1;
        }
    }
    entries[retained..].fill(EMPTY_METHOD_CACHE);
    retained
}

fn method_cache_live(heap: &crate::heap::Heap, entry: &MethodCache) -> bool {
    let key_live = !entry.proto.is_heap() || heap.is_live(entry.proto);
    let owner_live = !entry.fact.owner.is_heap() || heap.is_live(entry.fact.owner);
    let callee_live = !entry.callee.is_heap() || heap.is_live(entry.callee);
    let env = match entry.target {
        Some(CallTarget::User(_, _, env)) => Some(env),
        _ => None,
    };
    key_live
        && owner_live
        && callee_live
        && env.is_none_or(|value| !value.is_heap() || heap.is_live(value))
}
