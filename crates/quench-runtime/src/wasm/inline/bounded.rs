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
                        update.emit(sink, None)?;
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

    fn emit(self, sink: &mut Sink<'_, 'a>, span: Option<Span<'_, 'a>>) -> Result<(), Diagnostic> {
        use Operator::*;
        let count = LocalGet {
            local_index: self.counter,
        };
        // The outer block remains. Zero visits must skip even a trapping
        // load. Otherwise replay the original access and signed operation.
        sink(count.clone())?;
        sink(I32Eqz)?;
        sink(BrIf { relative_depth: 0 })?;
        for row in self.binding {
            sink(row.clone())?;
        }
        if let Some(span) = span {
            span.check(sink, count.clone())?;
        }
        for row in self.operands {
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

/// A unit-stride byte write into a region with no reads for the rest of
/// this invocation. Only constructed when the instance dies at return.
struct Span<'s, 'a> {
    write: &'s [Operator<'a>],
    limit: i32,
}

impl<'s, 'a> Span<'s, 'a> {
    fn check(self, sink: &mut Sink<'_, 'a>, count: Operator<'a>) -> Result<(), Diagnostic> {
        use Operator::*;
        // Replay the first access, including the original trap. Its address
        // is now below limit. The remaining run fits iff count <= limit-start.
        // A nonzero static offset guarantees a trap before address wrap.
        for op in self.write {
            sink(op.clone())?;
        }
        sink(count)?;
        sink(I32Const { value: self.limit })?;
        for op in &self.write[..4] {
            sink(op.clone())?;
        }
        sink(I32Sub)?;
        sink(I32GtU)?;
        sink(If {
            blockty: BlockType::Empty,
        })?;
        let I32Store8 { memarg } = self.write[5] else {
            unreachable!()
        };
        sink(I32Const { value: self.limit })?;
        sink(I32Load8U { memarg })?;
        sink(Drop)?;
        sink(End)
    }
}

/// Resolve only straight-line scalar addresses. Unknown loads, escapes,
/// calls, growth or alternative control flow invalidate the whole proof.
#[derive(Default)]
struct Addresses {
    locals: std::collections::BTreeMap<u32, u32>,
    stack: Vec<Option<u32>>,
    // Only the last full-width store can establish an exact starting
    // index. Any later store (including an unknown address) replaces it.
    last_word: Option<(u64, u32)>,
}

impl Addresses {
    fn scan(&mut self, rows: &[Operator<'_>], limit: u64, first: Option<u64>) -> Option<()> {
        use Operator::*;
        for op in rows {
            match *op {
                Block { .. } | End => {}
                I32Const { value } => self.stack.push(Some(value as u32)),
                LocalGet { local_index } => self.stack.push(self.locals.get(&local_index).copied()),
                LocalSet { local_index } => {
                    self.locals.remove(&local_index);
                    if let Some(n) = self.stack.pop()? {
                        self.locals.insert(local_index, n);
                    }
                }
                I32Store { memarg } => {
                    let value = self.stack.pop()?;
                    let address = self.stack.pop()?.and_then(|a| u64::from(a).checked_add(memarg.offset));
                    self.last_word = address.zip(value);
                }
                I32Load8U { memarg } => {
                    let address = u64::from(self.stack.pop()??).checked_add(memarg.offset)?;
                    if address != first? {
                        return None;
                    }
                    self.stack.push(None);
                }
                I32Load { memarg } => {
                    let start = u64::from(self.stack.pop()??);
                    if start.checked_add(memarg.offset)?.checked_add(4)? > limit {
                        return None;
                    }
                    self.stack.push(None);
                }
                I32Sub | I32Add => {
                    self.stack.pop()?;
                    self.stack.pop()?;
                    self.stack.push(None);
                }
                _ => return None,
            }
        }
        Some(())
    }
}

pub(super) fn isolated<'a>(
    rows: &[Operator<'a>],
    memories: &[super::WasmMemory],
    sink: &mut Sink<'_, 'a>,
) -> Result<bool, Diagnostic> {
    use Operator::*;
    let Some(start) = rows.iter().position(|op| matches!(op, Loop { .. })) else {
        return Ok(false);
    };
    let Some(len) = rows[start..]
        .windows(3)
        .position(|ops| matches!(ops, [Br { relative_depth: 0 }, End, End]))
    else {
        return Ok(false);
    };
    let (prefix, rest) = rows.split_at(start);
    let (body, suffix) = rest.split_at(len + 2);
    // Normalize a same-address byte read to the zero-extended stored
    // value. The span proof below must still establish that the write
    // cannot alter the cell supplying the index.
    let forwarded;
    let body = if let [
        _,
        _,
        _,
        _,
        _,
        _,
        _,
        LocalGet { local_index: a },
        I32Load { memarg: x },
        LocalGet { local_index: b },
        I32Add,
        I32Const { value },
        I32Store8 { memarg: store },
        _,
        _,
        _,
        LocalGet { local_index: c },
        I32Load { memarg: y },
        LocalGet { local_index: d },
        I32Add,
        I32Load8U { memarg: read },
        tail @ ..,
    ] = body
    {
        if a != c || b != d || x.offset != y.offset || store.offset != read.offset {
            return Ok(false);
        }
        forwarded = body[..16]
            .iter()
            .cloned()
            .chain([I32Const { value: value & 255 }])
            .chain(tail.iter().cloned())
            .collect::<Vec<_>>();
        forwarded.as_slice()
    } else {
        body
    };
    let [
        ..,
        Block {
            blockty: BlockType::Empty,
        },
    ] = prefix
    else {
        return Ok(false);
    };
    let [
        Loop {
            blockty: BlockType::Empty,
        },
        _,
        _,
        _,
        LocalGet { local_index: arg },
        LocalSet { local_index: param },
        Block {
            blockty: BlockType::Empty,
        },
        LocalGet { local_index: a },
        I32Load { memarg: index },
        LocalGet { local_index: b },
        I32Add,
        I32Const { .. },
        I32Store8 { memarg: byte },
        LocalGet { local_index: dst },
        _,
        I32Load { memarg: load },
        I32Const { value: 1 },
        I32Add,
        _,
        End,
        ..,
    ] = body
    else {
        return Ok(false);
    };
    let [memory] = memories else { return Ok(false) };
    if memory.import.is_some()
        || memory.ty.shared
        || memory.ty.memory64
        || byte.offset == 0
        || [a, b, dst] != [param; 3]
        || index.offset != load.offset
        || body.len() != 26
    {
        return Ok(false);
    }
    let mut addresses = Addresses::default();
    if addresses.scan(prefix, u64::MAX, None).is_none() || !addresses.stack.is_empty() {
        return Ok(false);
    }
    let Some(&base) = addresses.locals.get(arg) else {
        return Ok(false);
    };
    if load
        .offset
        .checked_add(u64::from(base) + 4)
        .is_none_or(|end| end > byte.offset)
    {
        return Ok(false);
    }
    let Some(limit) = memory
        .byte_length()
        .and_then(|n| (n as u64).checked_sub(byte.offset))
        .and_then(|n| i32::try_from(n).ok())
    else {
        return Ok(false);
    };
    let reduced: Vec<_> = body[..7].iter().chain(&body[13..]).cloned().collect();
    let Some(update) = Countdown::prove(&reduced, memories) else {
        return Ok(false);
    };
    addresses.locals.remove(&update.counter);
    addresses.locals.remove(param);
    // Span::check replays exactly the first store on the nonempty
    // path. Later stores advance by one without wrap, so a read of
    // this byte sees the same value even when the loop was skipped.
    let first = addresses.last_word.and_then(|(address, seed)| {
        if address != load.offset.checked_add(u64::from(base))? {
            return None;
        }
        byte.offset.checked_add(u64::from(base.wrapping_add(seed)))
    });
    if addresses.scan(suffix, byte.offset, first).is_none() {
        return Ok(false);
    }
    for op in prefix {
        sink(op.clone())?;
    }
    update.emit(
        sink,
        Some(Span {
            write: &body[7..13],
            limit,
        }),
    )?;
    for op in suffix {
        sink(op.clone())?;
    }
    Ok(true)
}
