//! A non-reentrant call may lend one cell to its synchronous callbacks.
//! The proof follows solved bodies, including separate iterator versions.
use super::{Abstract, CallOperation, DecodeContext, Invocation, Point, ResidualProgram, Row, Solution, Solved};
use crate::bytecode::{Register, unfold};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_frame::Effect;
use crate::staged::{Allocation, Callee};

pub(super) struct Scope<'a> {
    pub stage: &'a Abstract,
    pub program: &'a ResidualProgram,
    pub ctx: DecodeContext<'a>,
    pub solution: &'a Solution,
}

impl Scope<'_> {
    /// A unique direct edge into this body. A released closure, ambiguous
    /// dispatch or a second caller invalidates this path.
    fn parent(&self, child: usize) -> Option<Point> {
        let body = self.solution.solved[child].as_ref()?;
        let f = self.program.function(body.source as usize);
        if self.stage.objects.callbacks.contains(body.source as usize)
            || f.kind.is_async() || f.kind.is_generator()
        {
            return None;
        }
        let &[parent] = self.solution.callers[child].as_slice() else { return None };
        let caller = self.solution.solved[parent as usize].as_ref()?;
        let mut edge = None;
        for (pc, row) in caller.before.iter().enumerate() {
            match row.as_ref().and_then(|r| r.effect) {
                Some(Effect::Direct(id)) if id as usize == child => {
                    if edge.replace((parent as usize, pc)).is_some() { return None }
                }
                Some(Effect::Call(..) | Effect::PendingCall | Effect::SuperCall(_) | Effect::Super(_)) => return None,
                Some(Effect::Callee(value)) if self.stage.host_value(value).is_none() => return None,
                _ => {}
            }
        }
        edge
    }

    pub(super) fn confined(&self, owner: usize, captures: &[Point], initialized: Option<usize>) -> Option<()> {
        let mut current = owner;
        // Every entry traces back to the root without reentering the
        // caller that installs the cell, even while evaluating arguments.
        for _ in 0..self.solution.solved.len() {
            if current == self.solution.entry { break }
            current = self.parent(current)?.0;
        }
        if current != self.solution.entry || !self.solution.callers[current].is_empty() {
            return None;
        }
        for &(callback, _) in captures {
            let (bridge, invoke) = self.parent(callback)?;
            let (creator, pass) = self.parent(bridge)?;
            if creator != owner || initialized.is_some_and(|at| pass <= at) { return None }
            let child = self.solution.solved[callback].as_ref()?;
            let position = self.fresh_argument(owner, pass, child.source)?;
            self.invoked(self.solution.solved[bridge].as_ref()?, invoke, position)?;
        }
        Some(())
    }

    /// A fresh closure from this invocation is the argument at the only
    /// call entering the iterator. No other predecessor can supply it.
    fn fresh_argument(&self, owner: usize, pc: usize, child: u32) -> Option<usize> {
        let body = self.solution.solved[owner].as_ref()?;
        let code = &self.solution.bodies[body.source as usize].as_ref()?.code;
        let site = Invocation::of(code[pc], self.ctx)?;
        if site.forwards || site.constructs() || body.before[pc].as_ref()?.arguments.is_some() {
            return None;
        }
        site.arguments.registers(&self.program.method_arguments).position(|reg| {
            let Some(at) = writer(self.program, body, code, pc, reg) else { return false };
            let Some(row) = &body.before[at] else { return false };
            let op = Row::decode_projected(code[at], self.ctx, (|| (), ()), false);
            row.effect.is_none() && matches!(op,
                Some(Row::Allocate { destination, allocation: Allocation::Closure { function }, .. })
                    if destination == reg && function == child)
        })
    }

    /// The iterator calls the same argument register, including on back edges.
    fn invoked(&self, body: &Solved, pc: usize, position: usize) -> Option<()> {
        let f = self.program.function(body.source as usize);
        if f.rest || !f.handlers.is_empty() || f.arguments_slot.is_some() || u32::from(f.registers) > RegisterSet::BITS {
            return None;
        }
        let code = &self.solution.bodies[body.source as usize].as_ref()?.code;
        // Use the same solved argument window as Emit. A gathered call
        // can invoke the parameter directly once its window is known.
        let row = body.before[pc].as_ref()?;
        let op = Row::decode_projected(code[pc], self.ctx, (|| (), ()), false)?
            .project_with(row.arguments, row.effect);
        let Row::Call(CallOperation::Site(site)) = op else { return None };
        let Callee::Register(reg) = site.callee else { return None };
        if !unfold::parameter_homes(f).contains(&(position.try_into().ok()?, reg)) {
            return None;
        }
        code.iter().all(|&ins| !writes(self.program, ins, reg)).then_some(())
    }
}

/// The reaching definition inside the argument setup. Never cross a join.
pub(super) fn writer(
    program: &ResidualProgram, body: &Solved, code: &[crate::bytecode::WideInstruction], pc: usize, reg: Register,
) -> Option<usize> {
    if u32::from(program.function(body.source as usize).registers) > RegisterSet::BITS { return None }
    (0..pc).rev().take_while(|at| !body.leaders.contains(at + 1))
        .find(|&at| writes(program, code[at], reg))
}

fn writes(program: &ResidualProgram, ins: crate::bytecode::WideInstruction, reg: Register) -> bool {
    transfer(ins, program, &program.field_sites, &program.superinstructions).1.contains(reg.index())
}
