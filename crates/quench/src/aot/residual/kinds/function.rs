//! The kinds of one function and of a whole analysis: its frame's kinds, its calls, and each closure's tag.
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
    /// Whether a call enters it other than as a construction, so its `this` may be an object made before the call.
    pub(in crate::aot::residual) plain: bool,
    pub(in crate::aot::residual) returns: Val,
    /// What a throw that leaves it may throw: the errors it, or a function it calls, raises and no handler of its
    /// own catches (`Val::Failure`), else `Unset`.
    pub(in crate::aot::residual) throws: Val,
    pub(in crate::aot::residual) states: crate::aot::residual::states::States,
    /// The relations between int registers that hold at each pc, beside its `states` (`trails::LeTable`).
    pub(in crate::aot::residual) relations: Vec<LeTable>,
    /// Which arena regions own the objects it allocates (`regions::mark_regions`).
    pub(in crate::aot::residual) regions: Regions,
    /// Each loop's element-access summary, by head pc (`loop_access`).
    pub(in crate::aot::residual) loops: crate::aot::residual::loop_access::Table,
    /// Why an instruction it reaches has no residual, each naming its pc: nothing runs past a refused instruction, and
    /// the program is refused with every function's refusals at once (`refused`).
    pub(in crate::aot::residual) refusals: Vec<String>,
    /// The array unions (`union::array_union`) its `states` hold, in their order: what each round's `union::link_arrays`
    /// reads of them, taken once per solve, so a function the round reuses is not walked again.
    pub(in crate::aot::residual) state_unions: Vec<Rc<[(u32, u32)]>>,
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
    /// The count `f.apply(t, arguments)` forwards to `callee`: the calls' one count, or where they pass several, the
    /// parameters' (the most any call passes, a shorter call's missing ones `undefined`), which a callee that reads no
    /// `arguments` cannot tell from each call's own. `None` where neither holds.
    pub(in crate::aot::residual) fn forwarded_count(
        &self,
        bodies: &crate::aot::residual::bodies::Bodies,
        callee: u32,
    ) -> Option<usize> {
        match self.argc {
            Argc::Count(count) => Some(count),
            Argc::Varies if !bodies.reads_arguments(callee) => Some(self.params.len()),
            Argc::Varies | Argc::Unset => None,
        }
    }

    pub(super) fn called(params: Vec<Val>, this: Val) -> Self {
        Self {
            params,
            this,
            argc: Argc::Unset,
            plain: false,
            returns: Val::Unset,
            throws: Val::Unset,
            states: crate::aot::residual::states::States::default(),
            relations: Vec::new(),
            regions: Regions::default(),
            loops: Vec::new(),
            refusals: Vec::new(),
            state_unions: Vec::new(),
        }
    }
}

/// A call the analysis saw: the callee, its arguments and its `this`, and the site (caller, pc) of a plain call of
/// one closure, which a copy of the callee could take (`bodies::Specialized`).
pub(in crate::aot::residual) type Call = (u32, Vec<Val>, Val, Option<(u32, u32)>);

/// What a round of the analysis gathers beside each function's kinds: its calls, and the facts
/// it joins into the heap's (`heap::Facts`).
pub(in crate::aot::residual) struct Out {
    pub(in crate::aot::residual) calls: Vec<Call>,
    pub(in crate::aot::residual) facts: crate::aot::residual::heap::Facts,
}

/// The kinds of the functions a residual program reaches from its entry, the module body
/// the program's function 0 wraps (`entry`), which the image's `main` runs.
pub(in crate::aot::residual) struct Analysis {
    pub(in crate::aot::residual) entry: u32,
    /// Each function's instructions, with the calls of small leaf closures unfolded (`bodies`).
    pub(in crate::aot::residual) bodies: crate::aot::residual::bodies::Bodies,
    pub(in crate::aot::residual) functions: Vec<Option<FunctionKinds>>,
    pub(in crate::aot::residual) facts: crate::aot::residual::heap::Facts,
    /// The classes whose objects carry their class word (`union::tagged`).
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

/// Whether `instruction` may raise in the kinds `state`: a named field read or write of an object that may be
/// `null`, whose fault is the TypeError (`heap::NULL_FAULT_BYTES`).
pub(super) fn raising(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    faulting_object(cx, state, instruction).is_some()
}

/// The object a field read or write of `instruction` faults on where it may be null: its frame slot (`None` for
/// `this`) and kind.
pub(in crate::aot::residual) fn faulting_object(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Option<(Option<usize>, Val)> {
    let maybe_null = |kind: &Val| {
        matches!(
            kind,
            Val::Ref(_)
                | Val::Nullish(_)
                | Val::Null
                | Val::Closures(_, true)
                | Val::Union(_, true)
        )
    };
    let op = instruction.op();
    let slot = if op.immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup {
        let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
            instruction.field_lookup()
        else {
            return None;
        };
        match (base.register_index(), base.local_index()) {
            (Some(register), _) => Some(usize::from(register)),
            (None, Some(slot)) => Some(cx.registers + usize::from(slot)),
            (None, None) => None,
        }
    } else if op.traits().has(Traits::OWN_FIELD_WRITE) {
        crate::aot::residual::heap::written_object(instruction).map(usize::from)
    } else {
        return None;
    };
    let kind = match slot {
        Some(slot) => state.get(slot)?,
        None => cx.this,
    };
    maybe_null(kind).then_some((slot, *kind))
}

/// The functions a call or construction at `pc` may run, as the callee register's kind names them (none for a
/// host function, which raises nothing the image admits); `None` where the kinds do not name them.
pub(in crate::aot::residual) fn called(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> Option<Vec<u32>> {
    if instruction.op().control_flow_layout() != quench_runtime::bytecode::ControlFlowLayout::Call {
        return Some(Vec::new());
    }
    match state.get(usize::from(instruction.register_b()))? {
        Val::Closure(function)
        | Val::Bound(function)
        | Val::Invoke(function)
        | Val::Apply(function) => Some(vec![*function]),
        Val::Closures(functions, _) => Some(functions.get().to_vec()),
        Val::Method(atom) => {
            crate::aot::residual::union::targets(cx, state, pc, instruction, *atom)
                .ok()
                .map(|targets| crate::aot::residual::union::callees(&targets))
        }
        Val::Log
        | Val::LogBind
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::Matcher(_)
        | Val::Constructor(_)
        | Val::Export(_)
        | Val::LineNext => Some(Vec::new()),
        kind if kind.host_method() => Some(Vec::new()),
        // A callee no round has solved yet calls nothing so far, as its call answers nothing (`ops::call`).
        Val::Unset => Some(Vec::new()),
        _ => None,
    }
}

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
        known.states.values().for_each(&mut add);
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

/// The arena regions that own a function's objects (`regions::mark_regions`, `iteration_regions`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::aot::residual) struct Regions {
    /// Whether nothing it allocates outlives its return: an object it builds once may live in its frame.
    pub(in crate::aot::residual) dies_at_return: bool,
    /// Whether its objects bump a region it opens at entry and releases at each return: those that die at its return,
    /// unless a loop of it keeps allocating where no iteration frees (`iteration_regions`).
    pub(in crate::aot::residual) function: bool,
    /// The innermost loops, as `(head, latch)`, whose iterations own the objects they allocate: each back edge rewinds
    /// the region to the top it had on entering.
    pub(in crate::aot::residual) iterations: Vec<(usize, usize)>,
}
