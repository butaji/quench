//! The inlining a call site of a unit plans: the callees its site links, the budget each takes, and the
//! alternatives a site keeps (`Planner::inline`).

use super::*;

impl Planner<'_, '_> {
    /// The callees the call at `pc` of `function` inlines: each target its site linked that
    /// inlines within the budget, as the call's switch; any other callee takes the call.
    /// With whether the call has run: a call the plan may not inline counts as run.
    pub(super) fn inline(
        &mut self,
        function: u32,
        pc: u32,
        instruction: WideInstruction,
        depth: usize,
        forwarded: bool,
        weight: u64,
    ) -> (Vec<InlinedPlan>, bool) {
        if !Operation::<u64, ()>::is_plain_call(instruction) {
            return (Vec::new(), false);
        }
        if !returns_or_keeps(instruction)
            || instruction.direct_eval()
            || instruction.parameter_eval()
            || depth >= MAX_INLINING_DEPTH
        {
            return (Vec::new(), true);
        }
        let found = self.site_targets(function, pc, forwarded);
        // A call of an inlined callee that inlines none of its targets leaves the unit at every run (the lowering
        // makes calls from the caller's own frame only): it blocks its callee, which stays its own unit.
        if depth > 0 && found.is_empty() {
            return (Vec::new(), true);
        }
        let ran = !found.is_empty();
        self.inline_found(found, pc, instruction, depth, weight, ran)
    }

    /// The targets a call at `pc` of `function` links that a forwarded call (`forwarded`) or a
    /// plain call takes.
    fn site_targets(&self, function: u32, pc: u32, forwarded: bool) -> Vec<CallTarget> {
        // A forwarded call inlines the targets reached through the native; a plain call, the others.
        (self.targets)(function, pc)
            .into_iter()
            .filter_map(|target| match target.callee {
                CalleeBinding::Forwarded { callee, .. } => forwarded.then_some(CallTarget {
                    callee: CalleeBinding::Identity(callee),
                    ..target
                }),
                _ => (!forwarded).then_some(target),
            })
            .collect()
    }

    /// Inlines the `found` targets of a call at `pc`, each in turn, keeping the call's
    /// alternatives only if every target inlines (below the top level) and `ran` as given.
    fn inline_found(
        &mut self,
        found: Vec<CallTarget>,
        pc: u32,
        instruction: WideInstruction,
        depth: usize,
        weight: u64,
        ran: bool,
    ) -> (Vec<InlinedPlan>, bool) {
        let (targets, reserved, mark) = (
            found.len(),
            (self.registers, self.budget),
            self.survey_len(),
        );
        // The alternatives share the site's executions equally: the record keeps no split.
        let share = (weight / (targets.max(1) as u64)).max(1);
        // A target that does not inline gives back what it reserved (`inline_target`).
        let alternatives: Vec<_> = found
            .into_iter()
            .filter_map(|target| self.inline_target(target, pc, instruction, depth, share))
            .collect();
        // A site of a callee that misses a target would leave the unit there: its callee stays its own unit.
        if depth > 0 && alternatives.len() < targets {
            (self.registers, self.budget) = reserved;
            self.forget_after(mark);
            return (Vec::new(), true);
        }
        (alternatives, ran)
    }

    /// Whether the callee's code fits the inlining budget and the call's arguments fit its registers.
    fn within_budget(
        &self,
        target: CallTarget,
        instruction: WideInstruction,
        callee: &Function,
        code: &[WideInstruction],
    ) -> bool {
        matches!(self.entry(target, callee, code.len()), CallEntry::Inline(_))
            && ImmediateLayout::argument_count(instruction.imm()) <= callee.registers
    }

    /// The entry the call's callee takes, which the staged planner decides (`staged::plan_entry`): a
    /// linked identity is Stable, a function binding Static, and the callee's body inlines within
    /// the unit's remaining budget, capped by the policy's longest inlined body.
    fn entry(&self, target: CallTarget, callee: &Function, size: usize) -> CallEntry {
        let binding = match target.callee {
            CalleeBinding::Function => BindingTime::Static,
            CalleeBinding::Identity(_) | CalleeBinding::Forwarded { .. } => BindingTime::Stable,
        };
        let plan = DirectPlan {
            kind: CalleeKind::Script,
            identity: Identity::Guarded(target.identity().map_or(0, Value::to_bits)),
            sloppy: None,
            registers: callee.registers,
            returned: super::super::LANE_BODY_RETURNED,
            bound: None,
        };
        let budget = self.budget.min(self.max_inlined);
        plan_entry(
            Some(Resolved {
                plan,
                binding,
                body: Some(size),
            }),
            budget,
        )
    }

    /// The callee of `target`, whole, if it inlines within the budget (`inline_target` chooses).
    pub(super) fn inline_body(
        &mut self,
        target: CallTarget,
        instruction: WideInstruction,
        depth: usize,
    ) -> Option<InlinedPlan> {
        let callee = (self.body)(target.function)?;
        let code = decoded(callee);
        if !self.within_budget(target, instruction, callee, &code)
            || !lowerable(&code)
            || admit_callee(self.program, callee, target.callee).is_err()
        {
            return None;
        }
        let recovery = inline_recovery(self.program, callee, &target, &code);
        // The callee's registers and budget are reserved before its own calls plan, and given
        // back if one of them is not inlined.
        let (registers, budget) = (self.registers, self.budget);
        let base = Register::from_raw(u16::try_from(self.registers).ok()?);
        self.registers += u32::from(callee.registers);
        self.budget -= code.len();
        let plan = self.plan(target.function, code, callee.strict, depth + 1);
        if plan.blocked {
            (self.registers, self.budget) = (registers, budget);
            return None;
        }
        Some(InlinedPlan {
            target,
            recovery,
            base,
            registers: callee.registers,
            plan,
        })
    }
}
