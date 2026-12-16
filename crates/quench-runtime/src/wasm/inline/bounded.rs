//! Compose finite local loops in the shared operator stream.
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
    Block(Option<Counter>),
    Loop(Option<Counter>),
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
        memories: &[super::WasmMemory],
        sink: &mut Sink<'_, 'a>,
    ) -> Result<(), Diagnostic> {
        use Operator::*;
        let prior = std::mem::take(&mut self.prefix);
        self.prefix = match (prior, &op) {
            (Prefix::Loop(counter), _) => {
                if matches!(self.pending.as_slice(), [.., Br { relative_depth: 0 }, End]) {
                    // Exiting the loop branches over the enclosing block.
                    // Its end must immediately follow the loop's own end.
                    if matches!(op, End)
                        && let Some(repeat) = counter.as_ref().and_then(|c| c.prove(&self.pending))
                    {
                        for _ in 0..repeat.times {
                            for row in repeat.rows {
                                sink(row.clone())?;
                            }
                        }
                        self.pending.clear();
                    } else if matches!(op, End)
                        && let Some(update) = Countdown::prove(&self.pending, memories)
                    {
                        update.emit(sink)?;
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
            ) => Prefix::Block(Some(counter)),
            (
                _,
                Block {
                    blockty: BlockType::Empty,
                },
            ) => Prefix::Block(None),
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

/// One invariant, unshared i32 cell and a counter decreasing to zero.
/// Both arithmetic operations are modulo 2^32, so the unsigned initial
/// counter is the trip count, including when its sign bit is set.
struct Countdown<'s, 'a> {
    counter: u32,
    binding: &'s [Operator<'a>],
    operands: &'s [Operator<'a>],
    update: &'s [Operator<'a>],
}

impl<'s, 'a> Countdown<'s, 'a> {
    fn prove(ops: &'s [Operator<'a>], memories: &[super::WasmMemory]) -> Option<Self> {
        use Operator::*;
        let [
            Loop { .. },
            LocalGet {
                local_index: counter,
            },
            I32Eqz,
            BrIf { relative_depth: 1 },
            body @ ..,
            LocalGet { local_index: read },
            I32Const { value: 1 },
            I32Sub,
            LocalSet { local_index: write },
            Br { relative_depth: 0 },
            End,
        ] = ops
        else {
            return None;
        };
        // A copied leaf may bind a parameter before an empty result
        // block. Its local copy is idempotent only for invariant inputs.
        // Keep the copy on the nonempty path so its final value survives.
        let (binding, rows) = match body {
            [
                LocalGet { local_index: arg },
                LocalSet { local_index: param },
                Block {
                    blockty: BlockType::Empty,
                },
                rows @ ..,
                End,
            ] => {
                if arg == counter || param == counter {
                    return None;
                }
                (&body[..2], rows)
            }
            _ => (&body[..0], body),
        };
        let (writes, recurrence) = rows.split_at(rows.len().checked_sub(6)?);
        let [
            LocalGet { local_index: dst },
            LocalGet { local_index: src },
            I32Load { memarg: load },
            delta,
            I32Add | I32Sub,
            I32Store { memarg: store },
        ] = recurrence
        else {
            return None;
        };
        if counter != read
            || counter != write
            || src != dst
            || src == counter
            || load.memory != store.memory
            || load.offset != store.offset
            || memories.get(load.memory as usize)?.ty.shared
        {
            return None;
        }
        let invariant = |op: &Operator<'_>| {
            matches!(op, I32Const { .. })
                || matches!(op, LocalGet { local_index } if local_index != counter)
        };
        if !invariant(delta) {
            return None;
        }
        // An ordered sequence of invariant writes is idempotent, even if
        // they overlap each other. Only the recurrence reads memory. Prove
        // disjoint byte ranges using the common base (offsets never wrap).
        for write in writes.chunks(3) {
            let [LocalGet { local_index }, value, I32Store { memarg }] = write else {
                return None;
            };
            if local_index != src
                || !invariant(value)
                || memarg.memory != load.memory
                || memarg.offset.abs_diff(load.offset) < 4
            {
                return None;
            }
        }
        Some(Self {
            counter: *counter,
            binding,
            operands: &rows[..rows.len() - 2],
            update: &recurrence[4..],
        })
    }

    fn emit(self, sink: &mut Sink<'_, 'a>) -> Result<(), Diagnostic> {
        use Operator::*;
        let count = LocalGet {
            local_index: self.counter,
        };
        // The outer block remains. Zero visits must skip even a trapping
        // load. Otherwise replay the original access and signed operation.
        sink(count.clone())?;
        sink(I32Eqz)?;
        sink(BrIf { relative_depth: 0 })?;
        for row in self.binding.iter().chain(self.operands) {
            sink(row.clone())?;
        }
        sink(count)?;
        sink(I32Mul)?;
        for row in self.update {
            sink(row.clone())?;
        }
        sink(I32Const { value: 0 })?;
        sink(LocalSet {
            local_index: self.counter,
        })
    }
}
