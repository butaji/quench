//! Admit only a single procedure in a bounded loop whose argument setup
//! is invariant. A skipped iteration may change private cells alone.
use super::*;
use crate::staged::abstract_flow::Body;
use crate::staged::{
    Invocation,
    counted_loop::{LoopPhase, Window},
};

pub(in super::super) struct Repeat {
    window: Window,
    limit: Slot,
    count: usize,
}

impl Repeat {
    pub(in super::super) fn prove(
        execution: &calls::Execution<'_>,
        caller: &AbstractFrame,
        target: usize,
        site: Invocation,
    ) -> Option<Self> {
        let (source, pc) = caller.at;
        let pc = pc as usize;
        let body = execution.solution.bodies[source as usize].as_ref()?;
        let callee = execution.solution.solved[target].as_ref()?;
        if site.returns
            || site.forwards
            || callee.count != crate::staged::abstract_flow::Count::Zero
        {
            return None;
        }
        let step = *body.code.get(pc + 1)?;
        let Row::CountedLoop {
            phase: LoopPhase::Step,
            register,
            window,
            ..
        } = Row::decode_counted_loop(step)?
        else {
            return None;
        };
        let repeat = Self::bounded(caller, Window(window))?;
        let head = step.jump_target() as usize;
        repeat.invariant(execution, body, source, head..=pc, register, site)?;
        Some(repeat)
    }

    fn bounded(caller: &AbstractFrame, window: Window) -> Option<Self> {
        let start = singleton(caller.slot(window.counter()))? as i32;
        let limit = caller.slot(window.limit());
        let end = singleton(limit)? as i32;
        let count = usize::try_from(end.checked_sub(start)?).ok()?;
        if count < usize::from(u8::MAX)
            || end == i32::MAX
            || singleton(caller.slot(window.step()))? != 1
        {
            return None;
        }
        Some(Self {
            window,
            limit,
            count,
        })
    }

    #[cold]
    fn invariant(
        &self,
        execution: &calls::Execution<'_>,
        body: &Body<'_>,
        source: u32,
        range: std::ops::RangeInclusive<usize>,
        visible: Register,
        site: Invocation,
    ) -> Option<()> {
        let head = *range.start();
        let call = *range.end();
        if head > call {
            return None;
        }
        for pc in range {
            let ins = body.code[pc];
            if ins.returns_from_frame() {
                return None;
            }
            if pc != call {
                let row = Row::decode_projected(ins, execution.context, ((), ()), true)?;
                Self::setup(row, site.callee, &body.code[pc + 1..call])?;
            }
            let invariant = |r| r != visible && !self.window.registers().contains(&r);
            if !crate::bytecode::unfold::read_registers(ins)
                .ok()?
                .into_iter()
                .all(invariant)
            {
                return None;
            }
            for r in ins.written_registers() {
                if !invariant(r) || !body.dead_at(execution.program, source, head, r) {
                    return None;
                }
            }
        }
        Some(())
    }

    #[cold]
    fn setup(row: Row, callee: crate::staged::Callee, rest: &[WideInstruction]) -> Option<()> {
        match row {
            Row::LoadConst { .. } | Row::Move { .. } => {}
            Row::GetField { destination, .. }
                if callee == crate::staged::Callee::Register(destination)
                    && rest
                        .iter()
                        .all(|ins| ins.defined_register() != Some(destination)) => {}
            _ => return None,
        }
        Some(())
    }

    #[cold]
    pub(in super::super) fn finish<R: Reduction>(
        self,
        run: &mut Run,
        recording: Recording,
        budget: &mut usize,
    ) -> Option<()> {
        let cycle = recording.close(run, self.count)?;
        let work = cycle.expressions.len().checked_add(cycle.fields.len())?;
        let cost = work.max(1).checked_mul(self.count)?;
        *budget = budget.checked_sub(cost)?;
        let kernel = Kernel::cycle(&cycle);
        if R::evaluate(&kernel)? == 0 {
            return None;
        }
        for carry in &cycle.fields {
            let slot = run.stage.objects.cells.get_mut(&carry.field)?;
            slot.value = AbstractValue::constant(carry.result.get());
        }
        run.frame.slots[usize::from(self.window.counter())] = self.limit;
        Some(())
    }
}
