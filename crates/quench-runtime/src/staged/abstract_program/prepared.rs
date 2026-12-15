//! Retain each source body and its liveness cache for all its summaries.
use super::*;
use crate::staged::{Operation, abstract_stage::AbstractValue};

pub(super) struct Solution {
    pub(super) readers: Readers,
    pub(super) callers: Vec<Vec<u32>>,
    pub(super) entry: usize,
    pub(super) solved: Vec<Option<Solved>>,
    pub(super) bodies: Vec<Option<Box<Body<'static>>>>,
}

#[cold]
pub(super) fn prepare(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    source: usize,
) -> Box<Body<'static>> {
    stage.prepare_scope(program, source);
    let function = program.function(source);
    let body = Box::new(Body::new(
        function,
        context,
        function.instructions().collect(),
    ));
    body.thresholds(stage, context);
    body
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

/// A function whose closure was released may be called by anything with anything.
#[cold]
pub(super) fn enter_released(stage: &mut Abstract, program: &ResidualProgram, calls: &mut Calls) {
    let anything = Passed {
        listed: Vec::new(),
        rest: Slot::ANY,
    };
    for released in stage.take_released() {
        stage.observe_call(released, None);
        let mut any = entered(stage, program, (Slot::ANY, &anything), released);
        stage.callback_entry(released, &mut any);
        calls.enter(stage, program, released, any);
        calls.pass_extras(stage, program, released, &anything);
    }
}

impl Body<'_> {
    /// A guard literal is a candidate widening threshold, never an
    /// assumption. A transfer that crosses it moves to the next one.
    fn thresholds(&self, stage: &mut Abstract, context: DecodeContext<'_>) {
        for block in &self.blocks.ranges {
            let Some(&test) = self.code[block.clone()].last() else {
                continue;
            };
            if let Some(Operation::CompareJump { left, right, .. }) =
                Operation::<AbstractValue, ()>::decode_projected(test, context, ((), ()), false)
            {
                for operand in [left, right] {
                    if let Some(value) = self.constants.integer(operand) {
                        stage.thresholds.insert(i64::from(value));
                    }
                }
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
            entry: entry as usize,
        }
    }
}

impl Solution {
    /// Recompute reachability after direct calls have become constants.
    /// A recursive group may now have only internal callers. An indirect
    /// call or an exposed callee requires keeping the original summaries.
    #[cold]
    pub(super) fn retain_called(&mut self) {
        let mut live = BitSet::new(self.solved.len());
        let mut work = vec![self.entry];
        while let Some(index) = work.pop() {
            if !live.insert(index) {
                continue;
            }
            let Some(body) = &self.solved[index] else {
                return;
            };
            for row in body.before.iter().flatten() {
                match row.effect {
                    Some(Effect::Direct(target)) => work.push(target as usize),
                    Some(Effect::Call(..) | Effect::Callee(_)) => return,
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
