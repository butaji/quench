//! Delay a pure conversion through copies to its proven observers.
//! The carrier is the original immutable text, including the absent case.
use super::{Body, Effect, ResidualProgram, Slot, Solved, prepared::isolated};
use crate::bytecode::{Op, Register};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_frame::TextPart;
use crate::staged::counted_loop::{CountedLoop, LoopPhase, LoopWindow, Trips};
use crate::staged::lifetime::Region;
use crate::typed_ir::IntRange;
use crate::vm::operations::BINARY_OP_CONCAT;

pub(super) fn resolve(
    program: &ResidualProgram,
    bodies: &[Option<Box<Body<'static>>>],
    solved: &mut [Option<Solved>],
) {
    for body in solved.iter_mut().flatten() {
        let function = program.function(body.source as usize);
        if !function.handlers.is_empty() || u32::from(function.registers) > RegisterSet::BITS {
            continue;
        }
        let Some(source) = bodies[body.source as usize].as_deref() else {
            continue;
        };
        let proof = Proof { program, source };
        for pc in 0..body.before.len() {
            if let Some(plan) = proof.plan(body, pc) {
                plan.apply(body);
            }
        }
    }
}

struct Proof<'a> {
    program: &'a ResidualProgram,
    source: &'a Body<'static>,
}

struct Plan {
    call: usize,
    result: Register,
    input: Register,
    text: Slot,
    prep: usize,
    copy: usize,
    window: LoopWindow,
    step: usize,
    count: Trips,
    output: Option<(usize, Effect)>,
}

impl Proof<'_> {
    fn access(&self, pc: usize) -> (RegisterSet, RegisterSet) {
        transfer(
            self.source.code[pc],
            self.program,
            &self.program.field_sites,
            &self.program.superinstructions,
        )
    }

    fn plan(&self, body: &Solved, call: usize) -> Option<Plan> {
        let before = body.before[call].as_ref()?;
        let Effect::NumberOr { source: input, row } = before.effect? else {
            return None;
        };
        let result = self.source.code[call].result_register();
        let text = before.slots[(input).index()];
        let copy = self.copy(body, call, result)?;
        let stride = copy + 1;
        let prep = stride + 1;
        let code = &self.source.code;
        let start = *code.get(prep)?;
        let edge = CountedLoop::decode(start)?;
        let window = edge.window;
        if !matches!(edge.phase, LoopPhase::Prep)
            || code[copy].register_a() != window.limit()
        {
            return None;
        }
        let step = (start.imm() as usize).checked_sub(1)?;
        let plan = Plan {
            call,
            result,
            input,
            text,
            prep,
            copy,
            window,
            step,
            count: Trips {
                row,
                spelling: None,
            },
            output: None,
        };
        self.prove(body, plan)
    }

    fn prove(&self, body: &Solved, mut plan: Plan) -> Option<Plan> {
        let result = plan.result;
        let stride = plan.copy + 1;
        self.window(body, &plan)?;
        if !self.private(body, &plan) {
            return None;
        }
        if !self
            .source
            .dead_at(self.program, body.source, stride, result)
        {
            plan.output = Some(self.output(body, &plan)?);
            plan.count.spelling = Some((result, Region));
        }
        Some(plan)
    }

    /// The number may also be observed through a single concatenation.
    /// Only the copied concatenation escapes, never its borrowed input.
    #[cold]
    fn output(&self, body: &Solved, p: &Plan) -> Option<(usize, Effect)> {
        if p.window.registers().contains(&p.result) {
            return None;
        }
        for pc in p.copy + 1..self.source.code.len() {
            let (reads, writes) = self.access(pc);
            if reads.contains((p.result).index()) {
                if pc <= p.step || !isolated(self.source, p.call, pc + 1) {
                    return None;
                }
                let parts = self.text_parts(body, pc, p.result)?;
                return Some((pc, Effect::Concatenate(parts)));
            }
            if writes.contains((p.result).index()) {
                return None;
            }
            if pc > p.step
                && crate::bytecode::instruction_successors(pc, self.source.code[pc]).as_slice()
                    != [pc + 1]
            {
                return None;
            }
        }
        None
    }

    fn text_parts(&self, body: &Solved, pc: usize, reg: Register) -> Option<[TextPart; 2]> {
        let ins = self.source.code[pc];
        if ins.op() != Op::Binary
            || ins.binary_operator() != BINARY_OP_CONCAT
            || ins.result_flags() != 0
            || body.before[pc].as_ref()?.effect.is_some()
            || !self.source.dead_at(self.program, body.source, pc + 1, reg)
        {
            return None;
        }
        let parts = [ins.operand_b(), ins.operand_c()];
        for operand in parts {
            if operand.register_index() == Some(reg) {
                continue;
            }
            let index = operand.constant_index()?;
            if !matches!(
                self.program.constants.get(usize::from(index)),
                Some(crate::bytecode::Constant::String(_))
            ) {
                return None;
            }
        }
        Some(parts.map(TextPart::Text))
    }

    fn copy(&self, body: &Solved, call: usize, result: Register) -> Option<usize> {
        let code = &self.source.code;
        let branch = call + 1;
        let missing = branch + 1;
        let present = code.get(branch)?.imm() as usize;
        if !matches!(
            body.before.get(branch)?.as_ref()?.effect,
            Some(Effect::Branch(true))
        ) || present != missing + 1
        {
            return None;
        }
        // Code between the join and the copy may branch, as long as every branch goes forward and lands no later than
        // the copy: then every path from the join reaches the copy with `result` untouched.
        let mut reach = present;
        for pc in present..code.len() {
            let ins = code[pc];
            let (reads, writes) = self.access(pc);
            if reads.contains((result).index()) {
                return (ins.op() == Op::Move && ins.register_b() == result && reach <= pc).then_some(pc);
            }
            let successors = crate::bytecode::instruction_successors(pc, ins);
            if writes.contains((result).index())
                || ins.returns_from_frame()
                || successors.is_empty()
                || successors.iter().any(|&next| next <= pc)
            {
                return None;
            }
            reach = successors.iter().fold(reach, |far, &next| far.max(next));
        }
        None
    }

    fn window(&self, body: &Solved, p: &Plan) -> Option<()> {
        let code = &self.source.code;
        let end = *code.get(p.step)?;
        let head = p.head();
        if p.step < head
            || !CountedLoop::decode(end).is_some_and(|edge| {
                matches!(edge.phase, LoopPhase::Step { .. }) && edge.window == p.window
            })
            || end.imm() as usize != head
            || !isolated(self.source, p.call, p.step + 1)
        {
            return None;
        }
        self.initialization(body, p, end.register_a())
    }

    fn initialization(&self, body: &Solved, p: &Plan, visible: Register) -> Option<()> {
        let code = &self.source.code;
        let init = code[p.prep + 1];
        let stride = code[p.prep - 1];
        if init.op() != Op::Move
            || init.register_a() != visible
            || init.register_b() != p.window.counter()
            || stride.op() != Op::LoadConst
            || stride.register_a() != p.window.step()
        {
            return None;
        }
        let before = body.before[p.prep].as_ref()?;
        for reg in p.window.halves() {
            if before.slots[(reg).index()].integer_range()? != (IntRange { min: 1, max: 1 }) {
                return None;
            }
        }
        for pc in [p.copy, p.prep, p.prep + 1, p.step] {
            if body.before[pc].as_ref()?.effect.is_some() {
                return None;
            }
        }
        Some(())
    }

    #[cold]
    fn private(&self, body: &Solved, p: &Plan) -> bool {
        let head = p.head();
        let visible = self.source.code[p.step].register_a();
        let dead = |pc, r| self.source.dead_at(self.program, body.source, pc, r);
        if p.window.registers().contains(&visible) || !dead(head, visible) {
            return false;
        }

        for pc in head..p.step {
            let (read, written) = self.access(pc);
            if p.window
                .registers().into_iter()
                .any(|r| (read | written).contains((r).index()))
            {
                return false;
            }
        }
        self.closed_exits(p, visible, dead)
    }

    #[cold]
    fn closed_exits(
        &self,
        p: &Plan,
        visible: Register,
        dead: impl Fn(usize, Register) -> bool,
    ) -> bool {
        let head = p.head();
        let blocks = &self.source.blocks;
        for (from, range) in blocks.ranges.iter().enumerate() {
            if !(p.prep..=p.step).contains(&(range.end - 1)) {
                continue;
            }
            for &to in &blocks.targets[from] {
                let pc = blocks.ranges[to].start;
                if range.end > head && (p.call + 1..head).contains(&pc) {
                    return false;
                }
                if !(p.prep + 1..=p.step).contains(&pc)
                    && p.window.registers().into_iter().chain([visible]).any(|r| !dead(pc, r))
                {
                    return false;
                }
            }
        }
        true
    }
}

impl Plan {
    fn head(&self) -> usize {
        let visible = self.prep + 1;
        visible + 1
    }

    fn apply(self, body: &mut Solved) {
        let Self {
            call,
            result,
            input,
            text,
            prep,
            copy,
            window,
            step,
            count,
            output,
        } = self;
        let rows = &mut body.before;
        rows[call].as_mut().unwrap().effect = Some(Effect::Alias(input));
        let last = if let Some((pc, effect)) = output {
            rows[pc].as_mut().unwrap().effect = Some(effect);
            pc
        } else {
            copy
        };
        for row in rows[call + 1..=last].iter_mut().flatten() {
            row.slots[(result).index()] = text;
        }
        for row in rows[prep - 1..=step].iter_mut().flatten() {
            row.slots[window.limit().index()] = text;
        }
        for row in rows[prep + 1..=step].iter_mut().flatten() {
            for reg in window.halves() {
                row.slots[(reg).index()] = Slot::of_ints(IntRange::FULL);
            }
        }
        rows[prep + 1].as_mut().unwrap().effect = Some(Effect::Virtual);
        for pc in [prep, step] {
            rows[pc].as_mut().unwrap().effect = Some(Effect::Trips(count));
        }
    }
}
