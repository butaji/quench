//! Compose finite local loops in the shared operator stream.
//! Only a candidate loop is buffered. If any proof fails, replay its operators
//! unchanged, including the back edge and its normal interrupt checks.
use super::{BlockType, Diagnostic, Operator, Sink};
use crate::wasm::I32BinaryOperator;
use crate::staged::induction::{IndexedValue, UnitWrites};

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
                        && let Some(limit) = UnitLimit::prove(&self.pending)
                    {
                        limit.emit(sink)?;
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
        // An inlined scalar helper wraps its result in a block. Keep the
        // stack height at each entry so nested bodies cannot consume it.
        enum Scope { Guard, Result(usize) }
        let mut scopes = smallvec::SmallVec::<[Scope; 4]>::new();
        for op in body {
            let (take, give) = match op {
                // Both arms must begin and end with an empty stack.
                // No branch can skip the latch or change the counter.
                If { blockty: BlockType::Empty } if depth == 1 => {
                    scopes.push(Scope::Guard);
                    (1, 0)
                }
                Else if matches!(scopes.last(), Some(Scope::Guard)) && depth == 0 => (0, 0),
                Block { blockty: BlockType::Type(wasmparser::ValType::I32) } => {
                    scopes.push(Scope::Result(depth));
                    (0, 0)
                }
                End => match scopes.pop()? {
                    Scope::Guard if depth == 0 => (0, 0),
                    Scope::Result(base) if depth == base + 1 => (0, 0),
                    _ => return None,
                },
                // Replay memory rows in order. A load replaces the address
                // with its value, and its bounds trap precedes the store.
                I32Load { .. } => (1, 1),
                I32Store { .. } => (2, 0),
                LocalGet { .. } | I32Const { .. } => (0, 1),
                LocalSet { local_index } if *local_index != self.local => (1, 0),
                LocalTee { local_index } if *local_index != self.local => (1, 1),
                _ if I32BinaryOperator::from_wasm(op).is_some() => (2, 1),
                _ => return None,
            };
            depth = depth.checked_sub(take)?;
            if let Some(Scope::Result(base)) = scopes.last() && depth < *base {
                return None;
            }
            depth += give;
        }
        if depth != 0 || !scopes.is_empty() {
            return None;
        }
        // Preserve the final counter for later readers. Evaluate with the
        // interpreter's own wrapping, signedness and trap rules. Never expand
        // beyond the same operator budget as an inlined leaf.
        let rows = &ops[5..ops.len() - 2];
        let mut value = self.start;
        for times in 0..=super::INTERPRETED_LEAF_OPERATORS / rows.len() {
            if guard.evaluate(value, *bound).ok()? != 0 {
                return Some(Repeat { rows, times });
            }
            value = step.evaluate(value, *delta).ok()?;
        }
        None
    }
}

/// A unit step toward an invariant endpoint cannot wrap before it
/// reaches equality. With no other loop effects, only the final local
/// is observable. Preserve the entry test for a zero-trip loop.
struct UnitLimit<'s, 'a> {
    comparison: &'s [Operator<'a>],
    counter: u32,
}

impl<'s, 'a> UnitLimit<'s, 'a> {
    fn prove(rows: &'s [Operator<'a>]) -> Option<Self> {
        use Operator::*;
        let [
            Loop {
                blockty: BlockType::Empty,
            },
            LocalGet {
                local_index: counter,
            },
            LocalGet { .. } | I32Const { .. },
            guard,
            BrIf { relative_depth: 1 },
            LocalGet { local_index: read },
            I32Const { value: 1 },
            step,
            LocalSet { local_index: write },
            Br { relative_depth: 0 },
            End,
        ] = rows
        else {
            return None;
        };
        if counter != read || read != write {
            return None;
        }
        match (guard, step) {
            (I32GeU | I32GeS, I32Add) | (I32LeU | I32LeS, I32Sub) => {}
            _ => return None,
        }
        Some(Self {
            comparison: &rows[1..4],
            counter: *counter,
        })
    }

    fn emit(self, sink: &mut Sink<'_, 'a>) -> Result<(), Diagnostic> {
        for op in self.comparison {
            sink(op.clone())?;
        }
        sink(Operator::BrIf { relative_depth: 0 })?;
        sink(self.comparison[1].clone())?;
        sink(Operator::LocalSet {
            local_index: self.counter,
        })
    }
}

/// A finite countdown composes either invariant effects or a modular sum.
struct Countdown<'s, 'a> {
    counter: u32,
    binding: &'s [Operator<'a>],
    body: Transfer<'s, 'a>,
}

enum Transfer<'s, 'a> {
    Once(&'s [Operator<'a>]),
    Sum { ceiling: Option<Ceiling<'s, 'a>>, operands: &'s [Operator<'a>], update: &'s [Operator<'a>] },
}

/// An unsigned inclusive ceiling on a word read from the copied receiver.
struct Ceiling<'s, 'a> {
    index: &'s [Operator<'a>],
    limit: &'s [Operator<'a>],
}

impl<'s, 'a> Ceiling<'s, 'a> {
    fn split(rows: &'s [Operator<'a>], base: u32) -> Option<(Self, &'s [Operator<'a>])> {
        use Operator::*;
        let [LocalGet { local_index }, I32Load { .. }, rhs @ ..] = rows else { return None };
        if *local_index != base { return None }
        let n = match rhs {
            [I32Const { .. }, ..] => 1,
            [LocalGet { local_index }, I32Load { .. }, ..] if *local_index == base => 2,
            _ => return None,
        };
        let (limit, tail) = rhs.split_at(n);
        let [I32GtU, If { blockty: BlockType::Empty }, Br { relative_depth: 1 }, End, rest @ ..] = tail
            else { return None };
        Some((Self { index: &rows[..2], limit }, rest))
    }

    fn tests(&self, key: &wasmparser::MemArg) -> bool {
        matches!(self.index[1], Operator::I32Load { memarg }
            if memarg.memory == key.memory && memarg.offset == key.offset)
    }

    // Enter the update only for a nonempty prefix. Compare count - 1
    // to the remaining distance so a full address range never overflows.
    // At UINT_MAX even a wrapped index still satisfies the guard.
    fn enter(&self, sink: &mut Sink<'_, 'a>, counter: u32) -> Result<(), Diagnostic> {
        use Operator::*;
        let replay = |sink: &mut Sink<'_, 'a>, rows: &[Operator<'a>]| {
            rows.iter().try_for_each(|op| sink(op.clone()))
        };
        replay(sink, self.index)?;
        replay(sink, self.limit)?;
        sink(I32LeU)?;
        sink(If { blockty: BlockType::Empty })?;
        replay(sink, self.limit)?;
        sink(I32Const { value: -1 })?;
        sink(I32Ne)?;
        sink(LocalGet { local_index: counter })?;
        sink(I32Const { value: 1 })?;
        sink(I32Sub)?;
        replay(sink, self.limit)?;
        replay(sink, self.index)?;
        sink(I32Sub)?;
        sink(I32GtU)?;
        sink(I32And)?;
        sink(If { blockty: BlockType::Empty })?;
        replay(sink, self.limit)?;
        replay(sink, self.index)?;
        sink(I32Sub)?;
        sink(I32Const { value: 1 })?;
        sink(I32Add)?;
        sink(LocalSet { local_index: counter })?;
        sink(End)
    }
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
        if counter != read || counter != write { return None }
        let invariant = |op: &Operator<'_>| {
            matches!(op, I32Const { .. })
                || matches!(op, LocalGet { local_index } if local_index != counter)
        };
        // An invariant store sequence is idempotent even when its writes
        // overlap. A guard either skips that sequence or repeats identical
        // bytes. When composed with a sum, every access must also be
        // disjoint from the evolving word. Keep the first visit intact
        // so that traps and the order of writes remain observable.
        let independent = |prefix: &[Operator<'_>], sum: Option<(u32, u32, u64)>| -> Option<()> {
            let permits = |addr: &Operator<'_>, arg: &wasmparser::MemArg| {
                invariant(addr) && memories.get(arg.memory as usize).is_some_and(|m| !m.ty.shared)
                    && sum.is_none_or(|(base, memory, offset)| {
                        matches!(addr, LocalGet { local_index } if *local_index == base)
                            && arg.memory == memory && arg.offset.abs_diff(offset) >= 4
                    })
            };
            let stores = match prefix {
                [addr, I32Load { memarg }, I32Eqz, If { blockty: BlockType::Empty }, body @ .., End]
                    if permits(addr, memarg) && !body.is_empty() => body,
                _ if sum.is_some() => prefix,
                _ => return None,
            };
            for write in stores.chunks(3) {
                let [addr, value, I32Store { memarg }] = write else { return None };
                if !permits(addr, memarg) || !invariant(value) { return None }
            }
            Some(())
        };
        if independent(rows, None).is_some() {
            return Some(Self { counter: *counter, binding, body: Transfer::Once(rows) });
        }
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
        if src != dst
            || src == counter
            || load.memory != store.memory
            || load.offset != store.offset
            || memories.get(load.memory as usize)?.ty.shared
        {
            return None;
        }
        if !invariant(delta) {
            return None;
        }
        let (ceiling, operands) = if let Some((guard, [])) = Ceiling::split(writes, *src) {
            // Br 1 must exit the copied leaf. A store cannot modify the bound.
            if binding.is_empty() || !guard.tests(load) || !matches!(delta, I32Const { value: 1 })
                || !matches!(recurrence[4], I32Add)
                || matches!(guard.limit.last()?, I32Load { memarg }
                    if memarg.memory != load.memory || memarg.offset.abs_diff(load.offset) < 4)
            { return None }
            (Some(guard), &recurrence[..4])
        } else {
            independent(writes, Some((*src, load.memory, load.offset)))?;
            (None, &rows[..rows.len() - 2])
        };
        Some(Self {
            counter: *counter,
            binding,
            body: Transfer::Sum { ceiling, operands, update: &recurrence[4..] },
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
        match self.body {
            Transfer::Once(rows) => for row in rows { sink(row.clone())?; },
            Transfer::Sum { ceiling, operands, update } => {
                if let Some(guard) = &ceiling { guard.enter(sink, self.counter)?; }
                for row in operands { sink(row.clone())?; }
                sink(count)?;
                sink(I32Mul)?;
                for row in update { sink(row.clone())?; }
                if ceiling.is_some() { sink(End)?; }
            }
        }
        sink(I32Const { value: 0 })?;
        sink(LocalSet {
            local_index: self.counter,
        })
    }
}

/// A private byte run with only proven endpoint observations.
/// Only constructed when the instance dies at return.
struct Span<'s, 'a> {
    write: &'s [Operator<'a>],
    value: IndexedValue<i32>,
    limit: i32,
    last: Option<u64>,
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
        sink(count.clone())?;
        sink(I32Const { value: self.limit })?;
        for op in &self.write[..4] {
            sink(op.clone())?;
        }
        sink(I32Sub)?;
        sink(I32GtU)?;
        sink(If {
            blockty: BlockType::Empty,
        })?;
        let I32Store8 { memarg } = self.write[self.write.len() - 1] else {
            unreachable!()
        };
        sink(I32Const { value: self.limit })?;
        sink(I32Load8U { memarg })?;
        sink(Drop)?;
        sink(End)?;
        // The zero-trip branch dominates this replay. The range check
        // above proves that the last address fits and cannot wrap.
        if let Some(offset) = self.last {
            sink(count.clone())?;
            match self.value {
                IndexedValue::Constant(value) => sink(I32Const { value })?,
                IndexedValue::Key => {
                    // The index cell still holds the seed. Compute the
                    // final key before store8 truncates it to a byte.
                    for op in &self.write[..2] {
                        sink(op.clone())?;
                    }
                    sink(count)?;
                    sink(I32Add)?;
                    sink(I32Const { value: 1 })?;
                    sink(I32Sub)?;
                }
            }
            sink(I32Store8 { memarg: wasmparser::MemArg { offset, ..memarg } })?;
        }
        Ok(())
    }
}

/// Resolve only straight-line scalar addresses. Unknown loads, escapes,
/// calls, growth or alternative control flow invalidate the whole proof.
#[derive(Clone, Copy, PartialEq)]
enum Address {
    Fixed(u32),
    Count,
    Unknown,
}

#[derive(Default)]
struct Addresses {
    locals: std::collections::BTreeMap<u32, Address>,
    stack: Vec<Address>,
    last: Option<u64>,
    // Only the last full-width store can establish an exact starting
    // index. Any later store (including an unknown address) replaces it.
    last_word: Option<(u64, u32)>,
}

impl Addresses {
    fn scan(&mut self, rows: &[Operator<'_>], limit: u64, first: Option<u64>, run: Option<UnitWrites>) -> Option<()> {
        use Operator::*;
        for op in rows {
            match *op {
                Block { .. } | End => {}
                I32Const { value } => self.stack.push(Address::Fixed(value as u32)),
                LocalGet { local_index } => self.stack.push(self.locals.get(&local_index).copied().unwrap_or(Address::Unknown)),
                LocalSet { local_index } => {
                    self.locals.insert(local_index, self.stack.pop()?);
                }
                I32Store { memarg } => {
                    let value = self.stack.pop()?;
                    self.last_word = match (self.stack.pop()?, value) {
                        (Address::Fixed(a), Address::Fixed(v)) => Some((u64::from(a).checked_add(memarg.offset)?, v)),
                        _ => None,
                    };
                }
                I32Load8U { memarg } => {
                    match self.stack.pop()? {
                        Address::Fixed(a) if u64::from(a).checked_add(memarg.offset)? == first? => {}
                        Address::Count => {
                            let offset = run?.last_offset(i64::try_from(first?).ok()?, 1)?;
                            if u64::try_from(offset).ok()? != memarg.offset { return None }
                            self.last = Some(memarg.offset);
                        }
                        _ => return None,
                    }
                    self.stack.push(Address::Unknown);
                }
                I32Load { memarg } => {
                    let Address::Fixed(a) = self.stack.pop()? else { return None };
                    let start = u64::from(a);
                    if start.checked_add(memarg.offset)?.checked_add(4)? > limit {
                        return None;
                    }
                    self.stack.push(Address::Unknown);
                }
                I32Sub | I32Add => {
                    self.stack.pop()?;
                    self.stack.pop()?;
                    self.stack.push(Address::Unknown);
                }
                _ => return None,
            }
        }
        Some(())
    }
}

/// Select the continuation of an empty-result if whose condition is false.
/// A nested else belongs to its own block. An outer else is live and must
/// stay in the normal stream until we can represent its continuation.
fn after_false_if<'r, 'a>(arm: &'r [Operator<'a>]) -> Option<&'r [Operator<'a>]> {
    let mut depth = 1;
    for (index, op) in arm.iter().enumerate() {
        if depth == 1 && matches!(op, Operator::Else) {
            return None;
        }
        depth = super::nesting_after(depth, op);
        if depth == 0 {
            return Some(&arm[index + 1..]);
        }
    }
    None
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
    // An inlined call can pass the ascending counter as a local.
    // Keep its origin until the prefix establishes both initial values.
    let bound;
    let mut requires_base = false;
    let (body, argument, ceiling) = if let [
        _, LocalGet { local_index: count }, _, _, LocalGet { local_index: arg },
        LocalGet { local_index: saved }, LocalGet { local_index: remaining },
        I32Sub, I32Const { value: initial }, I32Add,
        LocalSet { local_index: elem }, LocalSet { local_index: param }, Block { .. },
        callee @ ..
    ] = body {
        // Delay the nonzero proof until the caller prefix resolves the base.
        let mut callee = callee;
        while let [LocalGet { local_index }, I32Eqz, If { blockty: BlockType::Empty },
            arm @ ..] = callee
        {
            if local_index != param { return Ok(false) }
            let Some(rest) = after_false_if(arm) else { return Ok(false) };
            requires_base = true;
            callee = rest;
        }
        // A unit counter starting at one visits every unsigned key
        // exactly once. A return above a fixed ceiling selects a prefix.
        let (write, ceiling) = match callee {
            [LocalGet { local_index }, I32Const { value }, I32GtU,
                If { blockty: BlockType::Empty }, Br { relative_depth: 1 }, End, rest @ ..]
                if local_index == elem && *initial == 1 => (rest, Some(I32Const { value: *value })),
            // Once the index exceeds its invariant bound, the early
            // return prevents all further increments.
            _ if *initial == 1 && let Some((guard, write)) = Ceiling::split(callee, *param) => {
                if !matches!(write, [LocalGet { local_index: base }, I32Load { memarg: key }, ..]
                    if base == param && guard.tests(key)) { return Ok(false) }
                (write, guard.limit.last().cloned())
            }
            _ => (callee, None),
        };
        let [LocalGet { .. }, I32Load { .. }, LocalGet { .. }, I32Add,
            LocalGet { local_index: payload }, I32Store8 { .. }, tail @ ..] = write
        else { return Ok(false) };
        if count != remaining || elem != payload || [count, arg, param, saved].contains(&elem)
            || [count, param].contains(&saved)
            || tail.iter().chain(suffix).any(|op| matches!(op, LocalGet { local_index } if local_index == elem))
        {
            return Ok(false);
        }
        bound = body[..5].iter().chain(&body[11..13]).chain(&write[..4])
            .chain(&write[..2]).chain(&write[5..]).cloned().collect::<Vec<_>>();
        (bound.as_slice(), Some((*saved, *initial)), ceiling)
    } else {
        (body, None, None)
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
        rest @ ..,
    ] = body
    else {
        return Ok(false);
    };
    let (value, remaining) = match rest {
        [I32Const { value }, tail @ ..] => (IndexedValue::Constant(*value), tail),
        [LocalGet { local_index }, I32Load { memarg }, tail @ ..]
            if local_index == a && memarg.memory == index.memory && memarg.offset == index.offset =>
            (IndexedValue::Key, tail),
        _ => return Ok(false),
    };
    let [
        I32Store8 { memarg: byte },
        LocalGet { local_index: dst },
        _,
        I32Load { memarg: load },
        I32Const { value: stride },
        I32Add,
        _,
        End,
        ..,
    ] = remaining
    else {
        return Ok(false);
    };
    let after_write = body.len() - remaining.len() + 1;
    let [memory] = memories else { return Ok(false) };
    if memory.import.is_some()
        || memory.ty.shared
        || memory.ty.memory64
        || byte.offset == 0
        || [a, b, dst] != [param; 3]
        || index.offset != load.offset
        || remaining.len() != 14
    {
        return Ok(false);
    }
    let reduced: Vec<_> = body[..7].iter().chain(&body[after_write..]).cloned().collect();
    let Some(update) = Countdown::prove(&reduced, memories) else {
        return Ok(false);
    };
    let Some(run) = UnitWrites::prove(*stride) else { return Ok(false) };
    let mut addresses = Addresses::default();
    addresses.locals.insert(update.counter, Address::Count);
    if addresses.scan(prefix, u64::MAX, None, None).is_none() || !addresses.stack.is_empty() {
        return Ok(false);
    }
    let Some(&Address::Fixed(base)) = addresses.locals.get(arg) else {
        return Ok(false);
    };
    if requires_base && base == 0 { return Ok(false) }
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
    // Hoisting a word load across the zero-trip edge requires both
    // in-bounds access and independence from every possible loop store.
    if let Some(I32Load { memarg }) = &ceiling
        && (memarg.memory != load.memory || memarg.offset.abs_diff(load.offset) < 4
            || memarg.offset.checked_add(u64::from(base) + 4).is_none_or(|end| end > byte.offset))
    {
        return Ok(false);
    }
    let saved = (addresses.locals.get(&update.counter) == Some(&Address::Count)).then_some(run);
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
    let value = if let Some((local, initial)) = argument {
        let Some(key) = IndexedValue::<i32, _>::Argument(local).bind(|l| {
            first?;
            if addresses.locals.get(&l) != Some(&Address::Count) {
                return None;
            }
            Some((saved?, addresses.last_word?.1 as i32, initial))
        }) else { return Ok(false) };
        key
    } else {
        value
    };
    if addresses.scan(suffix, byte.offset, first, saved).is_none() {
        return Ok(false);
    }
    for op in prefix {
        sink(op.clone())?;
    }
    if let Some(value) = ceiling {
        // Only the private countdown changes. The saved input still
        // addresses the original observation, including a possible trap.
        let local_index = update.counter;
        let bound = |sink: &mut Sink<'_, 'a>| {
            if matches!(value, I32Load { .. }) {
                sink(I32Const { value: base as i32 })?;
            }
            sink(value.clone())
        };
        sink(LocalGet { local_index })?;
        bound(sink)?;
        sink(I32GtU)?;
        sink(If { blockty: BlockType::Empty })?;
        bound(sink)?;
        sink(LocalSet { local_index })?;
        sink(End)?;
    }
    update.emit(
        sink,
        Some(Span {
            write: &body[7..after_write],
            value,
            last: addresses.last,
            limit,
        }),
    )?;
    for op in suffix {
        sink(op.clone())?;
    }
    Ok(true)
}
