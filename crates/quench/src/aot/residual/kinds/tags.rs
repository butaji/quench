//! The closure tags: each function a closure set holds gets the tag its word carries, in an order the bound closures'
//! record bits fix (`closure_tags`).
use super::*;

/// The highest tag a record's low bits hold (`closed_code::CLOSURE_TAG_MASK`): a bound closure's tag is in them.
pub(super) const TAG_LIMIT: i64 = quench_layers::engine::closed_code::CLOSURE_TAG_MASK;

/// The members of each closure set `functions`' kinds or the heap's holds, and whether the set may be absent.
pub(super) fn closure_sets(
    functions: &[Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
) -> Vec<(Vec<u32>, bool)> {
    let mut sets: Vec<(Vec<u32>, bool)> = Vec::new();
    let mut add = |kind: &Val| {
        if let Val::Closures(members, absent) = kind {
            sets.push((members.get().to_vec(), *absent));
        }
    };
    for known in functions.iter().flatten() {
        known.params.iter().for_each(&mut add);
        add(&known.this);
        add(&known.returns);
        known.states.iter().flatten().flatten().for_each(&mut add);
    }
    facts.each_kind(&mut add);
    sets
}

/// The functions any closure set of `functions`' kinds or the heap's holds, with their tags (`Analysis::closure_tags`).
/// While they fit the tag bits a tag is the function's index plus 1, as it always was (`tag_order`).
pub(super) fn closure_tags(
    functions: &[Option<FunctionKinds>],
    facts: &crate::aot::residual::heap::Facts,
) -> Result<Vec<(u32, u32)>, String> {
    let sets = closure_sets(functions, facts);
    let mut members: Vec<u32> = sets
        .iter()
        .flat_map(|(set, _)| set.iter().copied())
        .collect();
    members.sort_unstable();
    members.dedup();
    // A set that may be absent is never called (a call tests its absence first, `call_closures` reads only present
    // sets), so only the present sets decode tags: a present set narrowed out of it is the one that does.
    let decoded: Vec<Vec<u32>> = sets
        .into_iter()
        .filter(|(_, absent)| !absent)
        .map(|(set, _)| set)
        .collect();
    let order = tag_order(members, &decoded, facts)?;
    let mut tags: Vec<(u32, u32)> = order
        .into_iter()
        .enumerate()
        .map(|(at, function)| (function, at as u32 + 1))
        .collect();
    tags.sort_unstable();
    Ok(tags)
}

/// The functions in tag order (`closure_tags`). Past the tag bits, the functions a bound one shares a present set
/// (`decoded`) with take the first tags, as do the bound ones (a record's bits carry them, and a set decodes its
/// members' tags by those bits); the rest follow, whose words are their tags whole, in sets of no bound one.
pub(super) fn tag_order(
    members: Vec<u32>,
    decoded: &[Vec<u32>],
    facts: &crate::aot::residual::heap::Facts,
) -> Result<Vec<u32>, String> {
    if members.len() as i64 <= TAG_LIMIT {
        return Ok(members);
    }
    let mut near: Vec<u32> = members
        .iter()
        .copied()
        .filter(|function| facts.bound(*function))
        .collect();
    for set in decoded
        .iter()
        .filter(|set| set.iter().any(|f| facts.bound(*f)))
    {
        near.extend(set.iter().copied());
    }
    near.sort_unstable();
    near.dedup();
    if near.len() as i64 > TAG_LIMIT {
        return Err(format!(
            "{} bound closures and their set partners past the tag bits",
            near.len()
        ));
    }
    let far = members.iter().filter(|f| near.binary_search(f).is_err());
    Ok(near.iter().chain(far).copied().collect())
}
