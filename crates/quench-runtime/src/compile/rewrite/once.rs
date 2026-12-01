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
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    let mut changed = false;
    let mut at = 0;
    while at < live.len() {
        let fused = SUPER_RULES.iter().find_map(|rule| {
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
        });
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
pub(super) fn rewrite_once(
    function: &mut BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &mut SiteTable<'_, FieldSite>,
    superinstructions: &[Superinstruction],
    current: &mut Option<CodeFacts>,
    scratch: &mut CompileScratch,
) -> bool {
    let rewrites_pair = |first: &Instr, second: &Instr| {
        !first.is_wide() && !second.is_wide() && !rules_for(first.op(), second.op()).is_empty()
    };
    // A pass without a rule-shaped pair changes nothing, and liveness is needed only to judge
    // pairs. A pair is an instruction and the next one that is not a `Nop`.
    let has_pair = (0..function.code.len()).any(|pc| {
        next_live(&function.code, pc)
            .is_some_and(|next| rewrites_pair(&function.code[pc], &function.code[next]))
    });
    if !has_pair {
        return false;
    }
    let Some(CodeLiveness {
        mut transfers,
        live,
        successors,
    }) = CodeLiveness::of(
        current,
        function,
        methods,
        field_sites.as_slice(),
        superinstructions,
        scratch,
    )
    else {
        return false;
    };
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    // A pair fuses in place: the replacement takes the first pc and the second becomes a `Nop`
    // that `remove_nops` drops once lowering ends. No pc moves, so the live sets, indexed by pc,
    // stay those of the code each pair is judged on.
    let mut rewritten = Vec::new();
    for index in 0..function.code.len() {
        let first = function.code[index];
        if first.op() == NOP || first.is_wide() {
            continue;
        }
        let Some(second_pc) = next_live(&function.code, index) else {
            continue;
        };
        let second = function.code[second_pc];
        // Every pc the pair swallows, the `Nop`s between included, must be a plain fallthrough.
        if second.is_wide() || (index + 1..=second_pc).any(|pc| protected.contains(pc)) {
            continue;
        }
        let rules = rules_for(first.op(), second.op());
        if rules.is_empty() {
            continue;
        }
        // The same control-flow facts justify frame roots and every removed register write.
        let original_definitions = liveness::definitions(first.as_wide(), superinstructions)
            | liveness::definitions(second.as_wide(), superinstructions);
        let live_out = liveness::live_out(&successors, &live, second_pc);
        let replacement = rules.iter().find_map(|&rule| {
            let replacement = apply_rule(
                rule,
                first,
                second,
                field_sites,
                &function.source_positions,
                index,
                second_pc,
            )?;
            let removed_definitions = original_definitions
                & !liveness::definitions(replacement.as_wide(), superinstructions);
            (live_out & removed_definitions == 0).then_some(replacement)
        });
        if let Some(instruction) = replacement {
            function.code[index] = instruction;
            function.code[second_pc] = Instr::new(NOP, 0, 0, 0, 0);
            rewritten.extend([index, second_pc]);
        }
    }
    if rewritten.is_empty() {
        *current = Some(CodeFacts::Live(CodeLiveness {
            transfers,
            live,
            successors,
        }));
        return false;
    }
    drop(live);
    scratch.recycle_successors(successors);
    update_transfers(
        &mut transfers,
        &rewritten,
        function,
        methods,
        field_sites.as_slice(),
        superinstructions,
    );
    *current = Some(CodeFacts::Transfers(transfers));
    true
}
