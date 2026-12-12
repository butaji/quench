use super::*;

pub(super) fn rewrite_super_window(
    function: &mut BcFunction,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
) -> bool {
    // The windows are over the live instructions: a `Nop` an earlier fusion left in place is
    // skipped, and the pcs it occupies are covered by the protected check of the window.
    let live = live_positions(&function.code);
    let matches_rule = |rule: &SuperRule| {
        live.windows(rule.pattern.len()).any(|window| {
            window
                .iter()
                .map(|&pc| function.code[pc].op())
                .eq(rule.pattern.iter().copied())
        })
    };
    if !SUPER_RULES.iter().any(matches_rule) {
        return false;
    }
    let protected = protected_of(function);
    let mut changed = false;
    let mut at = 0;
    while at < live.len() {
        let fused = fuse_at(function, &live, &protected, at, superinstructions);
        match fused {
            Some((instruction, width)) => {
                let positions = &live[at..at + width];
                function.code[positions[0]] = instruction;
                for &pc in &positions[1..] {
                    function.code[pc] = Instr::new(NOP, 0, 0, 0, 0);
                }
                at += width;
                changed = true;
            }
            None => at += 1,
        }
    }
    changed
}
/// The superinstruction that fuses the live instructions from `at` on, with the number of them it
/// covers, where a rule's window is plain and matches its pattern.
fn fuse_at(
    function: &BcFunction,
    live: &[usize],
    protected: &crate::bitset::BitSet,
    at: usize,
    superinstructions: &mut SiteTable<'_, Superinstruction>,
) -> Option<(Instr, usize)> {
    SUPER_RULES.iter().find_map(|rule| {
        let width = rule.pattern.len();
        let positions = live.get(at..at + width)?;
        let (first, last) = (positions[0], positions[width - 1]);
        if (first + 1..=last).any(|pc| protected.contains(pc))
            || positions.iter().any(|&pc| function.code[pc].is_wide())
            || positions
                .iter()
                .map(|&pc| function.code[pc].op())
                .ne(rule.pattern.iter().copied())
        {
            return None;
        }
        let window: Vec<Instr> = positions.iter().map(|&pc| function.code[pc]).collect();
        (rule.fuse)(&window, superinstructions).map(|instruction| (instruction, width))
    })
}

pub(super) fn rewrite_once(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
    preserve_returns: bool,
) -> bool {
    if !has_rewrite_pair(&function.code) {
        return false;
    }
    let fields = field_sites.as_slice();
    let Some(facts) =
        CodeLiveness::of(current, function, methods, fields, superinstructions, scratch)
    else {
        return false;
    };
    finish_rewrite_pass(function, methods, field_sites, superinstructions, current, scratch, preserve_returns, facts)
}

#[allow(clippy::too_many_arguments)]
fn finish_rewrite_pass(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
    preserve_returns: bool,
    facts: CodeLiveness,
) -> bool {
    let protected = protected_of(function);
    let rewritten = rewrite_pairs(function, field_sites, superinstructions, &protected, &facts, preserve_returns);
    if rewritten.is_empty() {
        *current = Some(CodeFacts::Live(facts));
        return false;
    }
    *current = Some(finish_rewrites(facts, &rewritten, function, methods, field_sites, superinstructions, scratch));
    true
}

/// The pcs a pass may not fuse across or into: the protected positions of `function`.
pub(super) fn protected_of(function: &BcFunction) -> crate::bitset::BitSet {
    protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    )
}

/// The facts of the code once pair rewrites changed the pcs `rewritten`: the transfers follow the
/// rewrites, and the liveness and successor tables are recycled.
fn finish_rewrites(
    mut facts: CodeLiveness,
    rewritten: &[usize],
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) -> CodeFacts {
    drop(facts.live);
    scratch.recycle_successors(facts.successors);
    update_transfers(
        &mut facts.transfers,
        rewritten,
        function,
        methods,
        field_sites.as_slice(),
        superinstructions,
    );
    CodeFacts::Transfers(facts.transfers)
}

/// Whether some pair of live instructions has a rewrite rule.
fn has_rewrite_pair(code: &[Instr]) -> bool {
    (0..code.len())
        .any(|pc| next_live(code, pc).is_some_and(|next| pair_rewrites(&code[pc], &code[next])))
}

/// Whether a pair of instructions, neither wide, has a rewrite rule.
fn pair_rewrites(first: &Instr, second: &Instr) -> bool {
    !first.is_wide() && !second.is_wide() && !rules_for(first.op(), second.op()).is_empty()
}

/// Rewrites each pair that a rule fuses in place, and returns the pcs it changed. A pair fuses
/// in place: the replacement takes the first pc and the second becomes a `Nop` that `remove_nops`
/// drops once lowering ends. No pc moves, so the live sets, indexed by pc, stay those of the code
/// each pair is judged on.
fn rewrite_pairs(
    function: &mut BcFunction,
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    protected: &crate::bitset::BitSet,
    facts: &CodeLiveness,
    preserve_returns: bool,
) -> Vec<usize> {
    let mut rewritten = Vec::new();
    for index in 0..function.code.len() {
        let Some((second_pc, rules)) = pair_rules(function, index, protected) else {
            continue;
        };
        // The same control-flow facts justify frame roots and every removed register write.
        let live_out = liveness::live_out(&facts.successors, &facts.live, second_pc);
        let replacement = pair_replacement(
            function,
            index,
            second_pc,
            rules,
            live_out,
            field_sites,
            superinstructions,
            preserve_returns,
        );
        if let Some(instruction) = replacement {
            function.code[index] = instruction;
            function.code[second_pc] = Instr::new(NOP, 0, 0, 0, 0);
            rewritten.extend([index, second_pc]);
        }
    }
    rewritten
}

/// The pc of the instruction a live instruction at `index` falls through to, with the rules that
/// may fuse the pair, where the pair is plain: neither wide, and nothing protected between them.
fn pair_rules(
    function: &BcFunction,
    index: usize,
    protected: &crate::bitset::BitSet,
) -> Option<(usize, &'static [Recipe])> {
    let first = function.code[index];
    if first.op() == NOP || first.is_wide() {
        return None;
    }
    let second_pc = next_live(&function.code, index)?;
    let second = function.code[second_pc];
    // Every pc the pair swallows, the `Nop`s between included, must be a plain fallthrough.
    if second.is_wide() || (index + 1..=second_pc).any(|pc| protected.contains(pc)) {
        return None;
    }
    let rules = rules_for(first.op(), second.op());
    (!rules.is_empty()).then_some((second_pc, rules))
}

/// The first rule's replacement for the pair at `index` and `second_pc` whose removed register
/// writes `live_out` does not keep live.
fn pair_replacement(
    function: &BcFunction,
    index: usize,
    second_pc: usize,
    rules: &[Recipe],
    live_out: RegisterSet,
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    preserve_returns: bool,
) -> Option<Instr> {
    let first = function.code[index];
    let second = function.code[second_pc];
    let original_definitions = liveness::definitions(first.as_wide(), superinstructions)
        | liveness::definitions(second.as_wide(), superinstructions);
    rules.iter().find_map(|&rule| {
        if preserve_returns && matches!(rule, Recipe::ReturnResult) {
            return None;
        }
        let replacement = apply_rule(
            rule,
            first,
            second,
            field_sites,
            &function.source_positions,
            index,
            second_pc,
        )?;
        let removed_definitions =
            original_definitions & !liveness::definitions(replacement.as_wide(), superinstructions);
        (live_out & removed_definitions == 0).then_some(replacement)
    })
}
