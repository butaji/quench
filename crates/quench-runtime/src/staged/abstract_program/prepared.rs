//! Retain each source body and its liveness cache for all its summaries.
use super::*;
use crate::staged::abstract_host::HostObject;
use crate::staged::host_rows::HostRow;
use crate::staged::{Operation, abstract_stage::AbstractValue};

pub(super) struct Solution {
    pub(super) proofs: quiet::Proofs,
    pub(super) fresh: Vec<Option<super::fresh::Fresh>>,
    pub(super) readers: Readers,
    pub(super) callers: Vec<Vec<u32>>,
    pub(super) entry: usize,
    pub(super) solved: Vec<Option<Solved>>,
    pub(super) bodies: Vec<Option<Box<Body<'static>>>>,
}

// No external entry into the interior of this range. Callers exclude handlers.
#[cold]
pub(super) fn isolated(body: &Body<'_>, start: usize, end: usize) -> bool {
    let blocks = &body.blocks;
    for (from, range) in blocks.ranges.iter().enumerate() {
        if (start..end).contains(&(range.end - 1)) {
            continue;
        }
        for &to in &blocks.targets[from] {
            let target = blocks.ranges[to].start;
            if target > start && target < end {
                return false;
            }
        }
    }
    true
}

impl Body<'_> {
    /// A guard literal is a candidate widening threshold, never an
    /// assumption. A transfer that crosses it moves to the next one.
    pub(super) fn thresholds(&self, stage: &mut Abstract, context: DecodeContext<'_>) {
        let mut dynamic = false;
        for block in &self.blocks.ranges {
            let Some(&test) = self.code[block.clone()].last() else {
                continue;
            };
            if let Some(Operation::CompareJump { left, right, .. }) =
                Operation::<AbstractValue, ()>::decode_projected(test, context, (|| (), ()), false)
            {
                dynamic |= left.register_index().is_some() && right.register_index().is_some();
                for operand in [left, right] {
                    if let Some(value) = self.constants.integer(operand) {
                        stage.thresholds.insert(i64::from(value));
                    }
                }
            }
        }
        if dynamic {
            self.loaded_thresholds(stage, context);
        }
    }

    /// A comparison against a register can select different literal bounds
    /// along different paths. Only code literals provide cuts, so even a
    /// moving bound in a recursive call cannot grow the cut set indefinitely.
    #[cold]
    fn loaded_thresholds(&self, stage: &mut Abstract, context: DecodeContext<'_>) {
        use crate::staged::meaning_facts::loaded_constant_index;
        for &ins in self.code.iter() {
            if let Some(index) = loaded_constant_index(ins)
                && let Some(value) = context.constant(index).and_then(|c| c.immediate())
                && let Some(integer) = value.as_int()
            {
                stage.thresholds.insert(i64::from(integer));
            }
        }
    }
}

impl Solution {
    pub(super) fn finish(
        stage: &mut Abstract,
        calls: Calls,
        entry: u32,
        solved: Vec<Option<Solved>>,
        bodies: Vec<Option<Box<Body<'static>>>>,
    ) -> Self {
        let readers = std::mem::take(&mut stage.readers);
        Self {
            solved,
            bodies,
            readers,
            callers: calls.callers,
            proofs: calls.proofs,
            fresh: calls.fresh,
            entry: entry as usize,
        }
    }
}

impl Solution {
    /// Recompute reachability after direct calls have become constants.
    /// A recursive group may now have only internal callers. An indirect
    /// call or an exposed callee requires keeping the original summaries.
    #[cold]
    pub(super) fn retain_called(&mut self, stage: &Abstract) {
        let mut live = BitSet::new(self.solved.len());
        let mut work = vec![self.entry];
        // A closure names a lexical source. Only Calls::resolve can select
        // an argument-specific version, and it records that choice as Direct.
        // Seed general bodies once on an unknown edge, then follow their
        // outgoing edges through the same worklist, including recursive ones.
        let mut general = Some(self.solved[..self.bodies.len()].iter().enumerate());
        while let Some(index) = work.pop() {
            if !live.insert(index) {
                continue;
            }
            let Some(body) = &self.solved[index] else {
                return;
            };
            for row in body.before.iter().flatten() {
                match row.effect {
                    Some(Effect::Direct(target) | Effect::Super(target)) => work.push(target as usize),
                    // A known numeric leaf has no guest targets. Keep the actual call.
                    Some(Effect::Callee(slot)) if matches!(
                        stage.host_value(slot), Some(HostObject::Operation(_, HostRow::ExactUnary(_)))
                    ) => {}
                    Some(Effect::Call(..) | Effect::PendingCall | Effect::Callee(_) | Effect::SuperCall(_)) => {
                        if let Some(roots) = general.take() {
                            work.extend(roots.filter_map(|(id, body)| body.as_ref().map(|_| id)));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (index, body) in self.solved.iter_mut().enumerate() {
            if !live.contains(index) {
                *body = None;
            }
        }
    }
}

/// A syntactic join can have just one executable predecessor. Only a
/// decided forward branch can remove an incoming edge here.
pub(super) fn linear(program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize) -> bool {
    if !body.leaders.contains(pc) { return true }
    if !program.function(body.source as usize).handlers.is_empty() { return false }
    let blocks = &source.blocks;
    let target = blocks.block_of[pc];
    let mut fallthrough = false;
    for (from, edges) in blocks.targets.iter().enumerate() {
        if !edges.contains(&target) { continue }
        let at = blocks.ranges[from].end - 1;
        let Some(row) = body.before[at].as_ref() else { continue };
        let ins = source.code[at];
        let decided = ins.op() == crate::bytecode::Op::JumpBinaryFalse
            && matches!(row.effect, Some(Effect::Branch(false)));
        if at + 1 == pc {
            fallthrough = edges.len() == 1 || decided;
        } else if !decided || ins.jump_target() as usize != pc {
            return false;
        }
    }
    fallthrough
}
