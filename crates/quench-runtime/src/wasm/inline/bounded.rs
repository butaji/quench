//! Compose small, statically finite local loops in the shared operator stream.
//! Only a candidate loop is buffered. If any proof fails, replay its operators
//! unchanged, including the back edge and its normal interrupt checks.
use super::{BlockType, Diagnostic, Operator, Sink};
use crate::wasm::I32BinaryOperator;

const WINDOW: usize = 32;

#[derive(Default)]
enum Prefix {
    #[default]
    Other,
    Constant(i32),
    Stored(Counter),
    Block(Counter),
    Loop(Counter),
}

struct Counter {
    local: u32,
    start: i32,
}

#[derive(Default)]
pub(super) struct Stream<'a> {
    prefix: Prefix,
    pending: Vec<Operator<'a>>,
}

impl<'a> Stream<'a> {
    pub(super) fn push(
        &mut self,
        op: Operator<'a>,
        sink: &mut Sink<'_, 'a>,
    ) -> Result<(), Diagnostic> {
        use Operator::*;
        let prior = std::mem::take(&mut self.prefix);
        self.prefix = match (prior, &op) {
            (Prefix::Loop(counter), _) => {
                if matches!(self.pending.last(), Some(End)) {
                    // Exiting the loop branches over the enclosing block.
                    // Its end must immediately follow the loop's own end.
                    if matches!(op, End)
                        && let Some(repeat) = counter.prove(&self.pending)
                    {
                        for _ in 0..repeat.times {
                            for row in repeat.rows {
                                sink(row.clone())?;
                            }
                        }
                        self.pending.clear();
                    }
                } else if self.pending.len() < WINDOW {
                    self.pending.push(op);
                    self.prefix = Prefix::Loop(counter);
                    return Ok(());
                }
                self.flush(sink)?;
                Prefix::Other
            }
            (
                Prefix::Block(counter),
                Loop {
                    blockty: BlockType::Empty,
                },
            ) => {
                self.pending.push(op);
                self.prefix = Prefix::Loop(counter);
                return Ok(());
            }
            (_, I32Const { value }) => Prefix::Constant(*value),
            (Prefix::Constant(start), LocalSet { local_index }) => Prefix::Stored(Counter {
                local: *local_index,
                start,
            }),
            (
                Prefix::Stored(counter),
                Block {
                    blockty: BlockType::Empty,
                },
            ) => Prefix::Block(counter),
            _ => Prefix::Other,
        };
        sink(op)
    }

    pub(super) fn flush(&mut self, sink: &mut Sink<'_, 'a>) -> Result<(), Diagnostic> {
        self.pending.drain(..).try_for_each(sink)
    }
}

/// The exit test succeeds after exactly this many stack-neutral iterations.
struct Repeat<'s, 'a> {
    rows: &'s [Operator<'a>],
    times: usize,
}

impl Counter {
    fn prove<'s, 'a>(&self, ops: &'s [Operator<'a>]) -> Option<Repeat<'s, 'a>> {
        use Operator::*;
        let [
            Loop { .. },
            LocalGet { local_index: test },
            I32Const { value: bound },
            guard,
            BrIf { relative_depth: 1 },
            body @ ..,
            LocalGet { local_index: read },
            I32Const { value: delta },
            step,
            LocalSet { local_index: write },
            Br { relative_depth: 0 },
            End,
        ] = ops
        else {
            return None;
        };
        if [*test, *read, *write] != [self.local; 3] {
            return None;
        }
        let guard = I32BinaryOperator::from_wasm(guard)?;
        let step = I32BinaryOperator::from_wasm(step)?;
        // A back edge can discard extra operands. Repeating the body without
        // that edge is sound only if it leaves the operand stack unchanged.
        let mut depth = 0usize;
        for op in body {
            let (take, give) = match op {
                LocalGet { .. } | I32Const { .. } => (0, 1),
                LocalSet { local_index } if *local_index != self.local => (1, 0),
                LocalTee { local_index } if *local_index != self.local => (1, 1),
                _ if I32BinaryOperator::from_wasm(op).is_some() => (2, 1),
                _ => return None,
            };
            depth = depth.checked_sub(take)? + give;
        }
        if depth != 0 {
            return None;
        }
        // Preserve the final counter for later readers. Evaluate with the
        // interpreter's own wrapping, signedness and trap rules. Never expand
        // beyond the bounded window, even for a finite loop.
        let rows = &ops[5..ops.len() - 2];
        let mut value = self.start;
        for times in 0..=WINDOW / rows.len() {
            if guard.evaluate(value, *bound).ok()? != 0 {
                return Some(Repeat { rows, times });
            }
            value = step.evaluate(value, *delta).ok()?;
        }
        None
    }
}
