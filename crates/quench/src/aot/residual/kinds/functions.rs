//! The kinds of one function and the records a solve keeps: `FunctionKinds`, `Analysis` and its closure tags.
use super::*;

/// The kinds of one function: its parameters', what it returns, and every register's (then
/// every environment local's) before each instruction, `None` where control never reaches.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::aot::residual) struct FunctionKinds {
    pub(in crate::aot::residual) params: Vec<Val>,
    /// Its `this`: the object a construction of it builds, else `undefined`.
    pub(in crate::aot::residual) this: Val,
    /// The argument count its calls pass (`enter`): a function reading `arguments` takes a copy per count (`group_by_count`).
    pub(in crate::aot::residual) argc: Argc,
    pub(in crate::aot::residual) returns: Val,
    /// What a throw that leaves it may throw: the errors it, or a function it calls, raises and no handler of its
    /// own catches (`Val::Failure`), else `Unset`.
    pub(in crate::aot::residual) throws: Val,
    pub(in crate::aot::residual) states: Vec<Option<Vec<Val>>>,
    /// The relations between int registers that hold at each pc, beside its `states` (`trails::LeTable`).
    pub(in crate::aot::residual) relations: Vec<LeTable>,
    /// Whether the objects it allocates die when it returns (`super::super::heap::owns_region`).
    pub(in crate::aot::residual) region: bool,
    /// Each loop's element-access summary, by head pc (`loop_access`).
    pub(in crate::aot::residual) loops: super::super::loop_access::Table,
    /// Why an instruction it reaches has no residual, each naming its pc: nothing runs past a refused instruction, and
    /// the program is refused with every function's refusals at once (`refused`).
    pub(in crate::aot::residual) refusals: Vec<String>,
}

/// The argument count a function's calls pass: none yet, one count, or several (its `arguments.length` is then not
/// a constant of the function, and it takes a copy per count, `group_by_count`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) enum Argc {
    Unset,
    Count(usize),
    Varies,
}

impl Argc {
    /// The count once a call passes `count` arguments: the first call's, and `Varies` once two calls differ.
    pub(super) fn with(self, count: usize) -> Self {
        match self {
            Self::Unset => Self::Count(count),
            Self::Count(known) if known == count => self,
            _ => Self::Varies,
        }
    }
}

impl FunctionKinds {
    pub(super) fn called(params: Vec<Val>, this: Val) -> Self {
        Self {
            params,
            this,
            argc: Argc::Unset,
            returns: Val::Unset,
            throws: Val::Unset,
            states: Vec::new(),
            relations: Vec::new(),
            region: false,
            loops: Vec::new(),
            refusals: Vec::new(),
        }
    }
}

/// A call the analysis saw: the callee, its arguments and its `this`, and the site (caller, pc) of a plain call of
/// one closure, which a copy of the callee could take (`super::super::bodies::Specialized`).
pub(in crate::aot::residual) type Call = (u32, Vec<Val>, Val, Option<(u32, u32)>);

/// What a round of the analysis gathers beside each function's kinds: its calls, and the facts
/// it joins into the heap's (`super::super::heap::Facts`).
pub(in crate::aot::residual) struct Out {
    pub(in crate::aot::residual) calls: Vec<Call>,
    pub(in crate::aot::residual) facts: super::super::heap::Facts,
}

/// The kinds of the functions a residual program reaches from its entry, the module body
/// the program's function 0 wraps (`entry`), which the image's `main` runs.
pub(in crate::aot::residual) struct Analysis {
    pub(in crate::aot::residual) entry: u32,
    /// Each function's instructions, with the calls of small leaf closures unfolded (`bodies`).
    pub(in crate::aot::residual) bodies: super::super::bodies::Bodies,
    pub(in crate::aot::residual) functions: Vec<Option<FunctionKinds>>,
    pub(in crate::aot::residual) facts: super::super::heap::Facts,
    /// The classes whose objects carry their class word (`super::super::union::tagged`).
    pub(in crate::aot::residual) tagged: Vec<u32>,
    /// The tag of each function any closure set holds (`Val::Closures`), by function (`closure_tags`): one tag per
    /// function across every set, so a set's word is the same word in every set that holds it.
    pub(in crate::aot::residual) closure_tags: Vec<(u32, u32)>,
    /// Whether a lowering found a union whose classes keep a field at different places (`field_place`): the fact on
    /// which `lowered` analyzes the program again with its layouts aligned.
    pub(in crate::aot::residual) split_fields: std::cell::Cell<bool>,
}

impl Analysis {
    /// The tag of `function` in a closure set's word (`Val::Closures`).
    pub(in crate::aot::residual) fn closure_tag(&self, function: u32) -> Result<i64, String> {
        self.closure_tags
            .binary_search_by_key(&function, |(member, _)| *member)
            .map(|at| i64::from(self.closure_tags[at].1))
            .map_err(|_| format!("function {function} in no closure set"))
    }

    /// Whether a set of `functions` holds each member's word whole: a member's tag past the record's tag bits, so the
    /// set's word is the tag, not a record with the tag in its bits (`closure_tags`).
    pub(in crate::aot::residual) fn whole_words(&self, functions: &[u32]) -> Result<bool, String> {
        let mut whole = false;
        for function in functions {
            whole |= self.closure_tag(*function)? > TAG_LIMIT;
        }
        Ok(whole)
    }
}

/// The highest tag a record's low bits hold (`closed_code::CLOSURE_TAG_MASK`): a bound closure's tag is in them.
const TAG_LIMIT: i64 = quench_layers::engine::closed_code::CLOSURE_TAG_MASK;

/// The members of each closure set `functions`' kinds or the heap's holds, and whether the set may be absent.
fn closure_sets(
    functions: &[Option<FunctionKinds>],
    facts: &super::super::heap::Facts,
) -> Vec<(Vec<u32>, bool)> {
    let mut sets: Vec<(Vec<u32>, bool)> = Vec::new();
    let mut add = |kind: &Val| {
        if let Val::Closures(members, absent) = kind {
            sets.push((members.to_vec(), *absent));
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
    facts: &super::super::heap::Facts,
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
fn tag_order(
    members: Vec<u32>,
    decoded: &[Vec<u32>],
    facts: &super::super::heap::Facts,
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
