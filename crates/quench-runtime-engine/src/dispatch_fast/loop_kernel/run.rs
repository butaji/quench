//! Running a loop kernel: entry facts, the trip count, chunks of columns, the scalar pass
//! over recurrences, the chunk's stores, and the registers written back.
use super::shape::{Arg, NodeOp, Scalar, Store, Stride};
use super::typed;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::tier_surface::TypedArrayKind;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

mod ops;
pub(crate) mod state;
mod trips;

use ops::{Column, operate};
pub(crate) use ops::{apply, arith, exact_int32};
use state::Span;
pub(crate) use state::State;
pub use state::StateOps1;
use trips::{fits, hazard, trip_count};

/// Iterations per chunk: each column holds this many f64s.
pub(crate) const CHUNK: usize = 256;
use crate::compiled::tier_policy::KERNEL_MIN_TRIP;
/// The shortest chunk a load/store distance may impose.
const MIN_CHUNK: usize = 16;
/// Most distinct base arrays a kernel reads or writes.
const MAX_BASES: usize = 8;
/// Slots of scalars, affine values and recurrences a run keeps on the stack.
const SLOTS: usize = 32;

/// `State::chunk` of an entry `enter` declined and counted itself (a short trip).
const DECLINE_COUNTED: usize = usize::MAX;

/// Work-clock units (typical-host nanoseconds) charged per kernel iteration.
const WORK_PER_ITERATION: u64 = 4;

#[quench_macros::ext(LoopKernelOps2)]
impl LoopKernel {
    /// Runs the loop from the registers' current state (module documentation): whether it ran any iteration.
    pub(crate) unsafe fn run(&self, cx: *mut LaneContext, r: Registers, ip: Ip) -> bool {
        // SAFETY: the kernel's state, used by one run at a time (the body calls nothing).
        let state: &mut State =
            unsafe { &mut **(*self.state.get()).get_or_insert_with(|| Box::new(State::EMPTY)) };
        let Some(()) = self.enter(cx, r, state) else {
            // Every declined entry counts, whatever declined it: a loop whose kernel never enters
            // stands down (`KERNEL_SHORT_DECLINES`) rather than trying again at each iteration's head.
            if state.chunk != DECLINE_COUNTED {
                self.declines.set(self.declines.get() + 1);
            }
            if quench_runtime::trace::Channel::LoopKernel.on() {
                eprintln!(
                    "loop-kernel: entry declined ({} declines)",
                    self.declines.get()
                );
            }
            return false;
        };
        // SAFETY: the kernel's scratch, used by one run at a time.
        let scratch = unsafe { &mut *self.scratch.get() };
        let columns = self.recurrence.columns(&self.shape) * CHUNK;
        if scratch.len() < columns {
            scratch.resize(columns, 0.0);
        }
        let done = self.chunks(state, scratch, cx, ip);
        if done == 0 {
            return false;
        }
        // The work clock counts the iterations the kernel ran in place of the records.
        quench_runtime::clock::charge_work(done * WORK_PER_ITERATION);
        self.write_back(state, r, done);
        true
    }

    /// The run's chunks from its first iteration, until the limit, the run's safepoint, or a
    /// chunk the kernel does not compute (the loop's records then run from there): the iterations
    /// the chunks ran.
    fn chunks(&self, state: &mut State, scratch: &mut [f64], cx: *mut LaneContext, ip: Ip) -> u64 {
        let mut done = 0u64;
        while done < state.limit {
            let len = (state.limit - done).min(state.chunk as u64) as usize;
            if !self.chunk(state, scratch, done, len) {
                // A chunk met a value the kernel does not compute: the loop's own records
                // run from its first iteration, now and at every later entry.
                if quench_runtime::trace::Channel::LoopKernel.on() {
                    eprintln!(
                        "loop-kernel: a chunk met a value the kernel does not compute; standing down"
                    );
                }
                self.stand_down(ip);
                break;
            }
            done += len as u64;
            if script_below_floor(cx) {
                break;
            }
        }
        done
    }

    /// The run's entry facts, or `None` where the kernel runs nothing.
    /// Every slot the shape uses is written here or by the run before it is read; the rest
    /// keep what an earlier run left and are never read.
    fn enter(&self, cx: *mut LaneContext, r: Registers, state: &mut State) -> Option<()> {
        let shape = &self.shape;
        state.chunk = CHUNK;
        for (slot, affine) in shape.affines.iter().enumerate() {
            state.firsts[slot] =
                i64::from(r.get(affine.register).as_int()?) + i64::from(affine.offset);
            state.steps[slot] = stride(affine.step, r)?;
        }
        let int32_trips = self.int32_trips(r)?;
        let start = state.firsts[usize::from(shape.counter)];
        self.scalars(cx, state, r)?;
        let step = state.steps[usize::from(shape.counter)];
        state.trip = trip_count(
            start as f64,
            step as f64,
            shape.relation,
            state.scalars[usize::from(shape.bound)],
        )
        .min(int32_trips);
        if state.trip < KERNEL_MIN_TRIP {
            self.declines.set(self.declines.get() + 1);
            state.chunk = DECLINE_COUNTED;
            return None;
        }
        for (slot, &(register, _)) in shape.phis.iter().enumerate() {
            state.phis[slot] = r.get(register).as_number()?;
        }
        // SAFETY: the running VM; the spans stay valid while the run calls and allocates nothing.
        let vm = unsafe { vm(cx) };
        for (slot, &register) in shape.bases.iter().enumerate() {
            state.spans[slot] = span(vm, r.get(register))?;
        }
        state.limit = self.limit(state)?;
        state.chunk = self.chunk_length(state)?;
        Some(())
    }

    /// The iterations every induction stays an int32 for. Every induction steps an int32 by an
    /// int32 (`i += 1`, `i -= h`), including one no element access reads (`s += h` over a string
    /// is no induction, and declines here). One that would leave int32 ends the run before it
    /// does: the loop's own records widen it, and their row notes the widening at its site
    /// (`operand_feedback`), which a run in f64 would hide.
    fn int32_trips(&self, r: Registers) -> Option<u64> {
        let mut trips = u64::MAX;
        for &(register, step) in &self.shape.inductions {
            let entry = i64::from(r.get(register).as_int()?);
            let step = stride(step, r)?;
            let room = if step > 0 {
                i64::from(i32::MAX) - entry
            } else {
                entry - i64::from(i32::MIN)
            };
            // A step of zero never leaves int32.
            if let Some(span) = room.checked_div(step.abs()) {
                trips = trips.min(span as u64);
            }
        }
        Some(trips)
    }

    /// The scalars' values at entry: constants, unwritten registers, and the loop-invariant
    /// arithmetic over them.
    fn scalars(&self, cx: *mut LaneContext, state: &mut State, r: Registers) -> Option<()> {
        for (slot, scalar) in self.shape.scalars.iter().enumerate() {
            state.scalars[slot] = match *scalar {
                Scalar::Const(value) => value,
                Scalar::Register(register) => r.get(register).as_number()?,
                Scalar::Capture(imm) => {
                    let (depth, slot) = (
                        ImmediateLayout::capture_depth(imm),
                        ImmediateLayout::capture_slot(imm),
                    );
                    super::super::capture_read_value(cx, depth, slot)?.as_number()?
                }
                Scalar::Length { register, atom } => {
                    // SAFETY: the running VM.
                    let vm = unsafe { vm(cx) };
                    let base = r.get(register);
                    // Another name is an own data field of a plain object, read once: the body calls
                    // nothing and stores only elements, so the field holds for the whole run.
                    let length = if atom == vm.length_atom {
                        super::super::own_length(vm, base)
                            .or_else(|| vm.typed_array_geometry_read(base, atom))
                    } else {
                        None
                    };
                    match length {
                        Some(length) => length.as_number()?,
                        None => {
                            let cache = vm.own_data_field_hint::<false>(base, atom)?;
                            vm.record_field_entry_hit(cache, base)?.as_number()?
                        }
                    }
                }
                Scalar::Computed { op, a, b } => apply(
                    op,
                    state.scalars[usize::from(a)],
                    state.scalars[usize::from(b)],
                ),
            };
        }
        Some(())
    }

    /// The iterations every access stays in bounds for, at most the trip count.
    fn limit(&self, state: &State) -> Option<u64> {
        let shape = &self.shape;
        let mut limit = state.trip;
        for node in &shape.nodes {
            if let NodeOp::Load { base, index } = node.op {
                let step = state.steps[usize::from(index)];
                limit = limit.min(fits(
                    state.firsts[usize::from(index)],
                    step,
                    state.spans[usize::from(base)].readable,
                ));
            }
        }
        for store in &shape.stores {
            let step = state.steps[usize::from(store.index)];
            limit = limit.min(fits(
                state.firsts[usize::from(store.index)],
                step,
                state.spans[usize::from(store.base)].writable,
            ));
        }
        (limit >= KERNEL_MIN_TRIP).then_some(limit)
    }

    /// The chunk length that keeps every load of a stored array from reading an element an
    /// earlier iteration of the chunk (or the same one, earlier in the body) stores.
    fn chunk_length(&self, state: &State) -> Option<usize> {
        let shape = &self.shape;
        let mut chunk = CHUNK;
        for (n, store) in shape.stores.iter().enumerate() {
            let stored = state.spans[usize::from(store.base)].base;
            // Two stores into one array through two registers would commit out of order.
            // Stores through one register were proved disjoint (`disjoint_stores`).
            if shape.stores[..n].iter().any(|other| {
                other.base != store.base && state.spans[usize::from(other.base)].base == stored
            }) {
                return None;
            }
            // A typed array's buffer may be another view's: only its own view reads it.
            if let Some((_, bytes)) = state.spans[usize::from(store.base)].typed {
                let shared = |span: &Span| {
                    span.base != stored
                        && span.typed.is_some_and(|(_, other)| overlaps(bytes, other))
                };
                if state.spans[..shape.bases.len()].iter().any(shared) {
                    return None;
                }
            }
            let step = state.steps[usize::from(store.index)];
            for &(node, order) in &shape.loads {
                let NodeOp::Load { base, index } = shape.nodes[usize::from(node)].op else {
                    continue;
                };
                if state.spans[usize::from(base)].base != stored {
                    continue;
                }
                if state.steps[usize::from(index)] != step {
                    return None;
                }
                let distance =
                    state.firsts[usize::from(index)] - state.firsts[usize::from(store.index)];
                chunk = chunk.min(hazard(distance, step, order < store.order)?);
            }
        }
        Some(chunk)
    }

    /// One chunk of `len` iterations from iteration `done`; `false` where it committed nothing.
    fn chunk(&self, state: &mut State, scratch: &mut [f64], done: u64, len: usize) -> bool {
        if !self.columns(state, scratch, done, len) {
            return false;
        }
        let phis = self.shape.phis.len();
        let iotas = super::recur::Iotas {
            firsts: &state.firsts,
            steps: &state.steps,
            done,
        };
        self.recurrence
            .run(&mut state.phis[..phis], &state.scalars, scratch, len, iotas);
        for &id in self.recurrence.side() {
            self.operator_column(state, scratch, usize::from(id), len);
        }
        if !self.stores_present(state, done, len) {
            return false;
        }
        self.commit(state, scratch, done, len);
        self.finals(state, scratch, done, len);
        true
    }

    /// The value `arg` has at the chunk's iteration `k` (`done + k` of the run), after the
    /// scalar pass wrote its columns.
    #[inline(always)]
    fn value(&self, state: &State, scratch: &[f64], arg: Arg, k: usize, done: u64) -> f64 {
        match arg {
            Arg::Col(node) => scratch[usize::from(node) * CHUNK + k],
            Arg::Phi(slot) => state.phis[usize::from(slot)],
            Arg::Scalar(slot) => state.scalars[usize::from(slot)],
            Arg::Affine(slot) => self.index(state, slot, done + k as u64) as f64,
        }
    }

    #[inline(always)]
    fn index(&self, state: &State, slot: u8, k: u64) -> i64 {
        state.firsts[usize::from(slot)] + state.steps[usize::from(slot)] * k as i64
    }

    /// The column operations: the loads, then the operators in node order (operands precede
    /// their users); `false` where a loaded element is no Number.
    fn columns(&self, state: &State, scratch: &mut [f64], done: u64, len: usize) -> bool {
        let mut numbers = true;
        for (id, node) in self.shape.nodes.iter().enumerate() {
            match node.op {
                NodeOp::Load { base, index } => {
                    numbers &=
                        self.load(state, &mut scratch[id * CHUNK..][..len], base, index, done);
                }
                NodeOp::Iota { .. } if node.dead || self.recurrence.unread_column(id) => {}
                NodeOp::Iota { index } => scratch[id * CHUNK..][..len]
                    .iter_mut()
                    .enumerate()
                    .for_each(|(k, o)| *o = self.index(state, index, done + k as u64) as f64),
                NodeOp::Arith(_) | NodeOp::Bits(_) | NodeOp::Cmp(_) => {}
            }
        }
        self.operators(state, scratch, len);
        numbers
    }

    /// The operators that read no recurrence, in node order: each a column of its own (`columns`).
    fn operators(&self, state: &State, scratch: &mut [f64], len: usize) {
        for (id, node) in self.shape.nodes.iter().enumerate() {
            if matches!(node.op, NodeOp::Arith(_) | NodeOp::Bits(_) | NodeOp::Cmp(_))
                && !node.seq
                && !node.hoisted
                && !node.dead
                && !self.recurrence.unread_column(id)
            {
                self.operator_column(state, scratch, id, len);
            }
        }
    }

    /// Node `id`'s operator over the columns and scalars it reads. A recurrence it reads is
    /// a column `depth` iterations late (`lagged`): before that, the values at entry of the
    /// recurrences it was copied through.
    fn operator_column(&self, state: &State, scratch: &mut [f64], id: usize, len: usize) {
        let node = self.shape.nodes[id];
        let base = scratch.as_mut_ptr();
        // SAFETY: a column `n` of the node's operands (or a lagged recurrence's) is another
        // node's, so it does not overlap the node's own; both lie inside `scratch`.
        let read = |n: usize, from: usize, to: usize| unsafe {
            std::slice::from_raw_parts(base.add(n * CHUNK + from), to - from)
        };
        let column = |arg: Arg, from: usize, to: usize| match arg {
            Arg::Col(n) => Column::Col(read(usize::from(n), from, to)),
            Arg::Scalar(slot) => Column::Scalar(state.scalars[usize::from(slot)]),
            Arg::Phi(p) => match self.lagged(p) {
                (_, depth) if from < depth => {
                    Column::Scalar(state.phis[self.lagged_entry(p, from)])
                }
                (n, depth) => Column::Col(read(n, from - depth, to - depth)),
            },
            Arg::Affine(_) => unreachable!("a column operation reads no affine value"),
        };
        let depth = |arg: Arg| {
            if let Arg::Phi(p) = arg {
                self.lagged(p).1
            } else {
                0
            }
        };
        let head = depth(node.a).max(depth(node.b)).min(len);
        // SAFETY: as above.
        let out = unsafe { std::slice::from_raw_parts_mut(base.add(id * CHUNK), len) };
        for k in 0..head {
            operate(
                node.op,
                &mut out[k..k + 1],
                column(node.a, k, k + 1),
                column(node.b, k, k + 1),
            );
        }
        operate(
            node.op,
            &mut out[head..],
            column(node.a, head, len),
            column(node.b, head, len),
        );
    }

    /// A lagged recurrence's column and how many iterations late it reads it.
    fn lagged(&self, p: u8) -> (usize, usize) {
        let (mut at, mut depth) = (p, 1);
        loop {
            match self.shape.phis[usize::from(at)].1 {
                Arg::Col(n) => return (usize::from(n), depth),
                Arg::Phi(q) => (at, depth) = (q, depth + 1),
                _ => unreachable!("a lagged recurrence ends as a column"),
            }
        }
    }

    /// The recurrence whose value at entry a lagged recurrence `p` has at iteration `k`.
    fn lagged_entry(&self, p: u8, k: usize) -> usize {
        let mut at = p;
        for _ in 0..k {
            let Arg::Phi(q) = self.shape.phis[usize::from(at)].1 else {
                unreachable!("within the lag")
            };
            at = q;
        }
        usize::from(at)
    }

    /// Decodes `bases[base][index + step * k]` into `out`; `false` where one is no Number.
    fn load(&self, state: &State, out: &mut [f64], base: u8, index: u8, done: u64) -> bool {
        let span = state.spans[usize::from(base)];
        let values = span.values;
        let first = self.index(state, index, done);
        let step = state.steps[usize::from(index)];
        if let Some((kind, _)) = span.typed {
            // SAFETY: `limit` keeps every index of the run below the span's readable length.
            unsafe { typed::load(kind, values.cast(), first, step, out) };
            return true;
        }
        // SAFETY: `limit` keeps every index of the run below the span's readable length.
        if span.double {
            return unsafe { quench_runtime::double_read_run(values.cast(), (first, step), out) };
        }
        unsafe { quench_runtime::word_read_run(values, (first, step), out) }
    }

    /// Whether every element the chunk's stores replace is present.
    fn stores_present(&self, state: &State, done: u64, len: usize) -> bool {
        self.shape.stores.iter().all(|store| {
            let span = state.spans[usize::from(store.base)];
            if span.typed.is_some() {
                return true;
            }
            let first = self.index(state, store.index, done);
            let step = state.steps[usize::from(store.index)];
            // SAFETY: `limit` keeps every index below the span's writable length.
            if span.double {
                return unsafe {
                    quench_runtime::double_stores_present(span.values.cast(), (first, step), len)
                };
            }
            unsafe { quench_runtime::word_stores_present(span.values, (first, step), len) }
        })
    }

    /// The chunk's stores, as `ArrayStorageProofs::replace` makes them.
    fn commit(&self, state: &State, scratch: &[f64], done: u64, len: usize) {
        for store in &self.shape.stores {
            self.commit_store(state, scratch, store, done, len);
        }
    }

    /// The chunk's stores to one array, as `ArrayStorageProofs::replace` makes them (`commit`).
    fn commit_store(&self, state: &State, scratch: &[f64], store: &Store, done: u64, len: usize) {
        let span = state.spans[usize::from(store.base)];
        let values = span.values;
        let first = self.index(state, store.index, done) as isize;
        let step = state.steps[usize::from(store.index)] as isize;
        if let Some((kind, _)) = span.typed {
            let numbers = (0..len).map(|k| self.value(state, scratch, store.value, k, done));
            // SAFETY: `limit` keeps every index below the span's writable length.
            unsafe { typed::store(kind, values.cast(), first, step, numbers) };
            return;
        }
        // SAFETY: `limit` keeps every index below the span's writable length.
        if span.double {
            unsafe {
                quench_runtime::double_write_run(
                    values.cast(),
                    (first as i64, step as i64),
                    len,
                    |k| self.value(state, scratch, store.value, k, done),
                )
            };
            return;
        }
        // SAFETY: as in `stores_present`; a Number needs no write barrier.
        unsafe {
            match store.value {
                Arg::Col(node) if step == 1 => {
                    let mut bits = [0u64; CHUNK];
                    let column = &scratch[usize::from(node) * CHUNK..][..len];
                    for (bits, &x) in bits.iter_mut().zip(column) {
                        *bits = Value::number_unpredictable(x).to_bits();
                    }
                    quench_runtime::staged::elements::concrete_replace_run(
                        values,
                        first as usize,
                        &bits[..len],
                    )
                }
                Arg::Col(node) => {
                    let column = scratch[usize::from(node) * CHUNK..][..len]
                        .iter()
                        .map(|&x| Value::number_unpredictable(x));
                    quench_runtime::staged::elements::concrete_replace_elements(
                        values, first, step, column,
                    )
                }
                value => {
                    let numbers = (0..len).map(|k| {
                        Value::number_unpredictable(self.value(state, scratch, value, k, done))
                    });
                    quench_runtime::staged::elements::concrete_replace_elements(
                        values, first, step, numbers,
                    )
                }
            }
        };
    }

    /// The written registers' values at the chunk's last iteration.
    fn finals(&self, state: &mut State, scratch: &[f64], done: u64, len: usize) {
        let shape = &self.shape;
        for slot in 0..shape.phis.len() {
            state.finals[slot] = state.phis[slot];
        }
        for (slot, &(_, arg)) in shape.temps.iter().enumerate() {
            state.finals[shape.phis.len() + slot] = self.value(state, scratch, arg, len - 1, done);
        }
    }

    /// Writes the registers as `done` iterations of the loop leave them.
    fn write_back(&self, state: &State, r: Registers, done: u64) {
        let shape = &self.shape;
        for &(register, step) in &shape.inductions {
            let entry = r.get(register).as_int().map_or(0, i64::from);
            let step = stride(step, r).unwrap_or(0);
            r.set(register, Value::number((entry + step * done as i64) as f64));
        }
        for (slot, &(register, _)) in shape.phis.iter().chain(&shape.temps).enumerate() {
            r.set(register, Value::number(state.finals[slot]));
        }
    }
}

/// An affine value's step at entry; `None` for a register step that is no nonzero int32.
fn stride(step: Stride, r: Registers) -> Option<i64> {
    match step {
        Stride::Const(step) => Some(i64::from(step)),
        Stride::Register(register, negative) => {
            let value = i64::from(r.get(register).as_int().filter(|&value| value != 0)?);
            Some(if negative { -value } else { value })
        }
    }
}

/// Whether two byte ranges, (start, length), share a byte.
fn overlaps((a, a_length): (usize, usize), (b, b_length): (usize, usize)) -> bool {
    a < b + b_length && b < a + a_length
}

/// The span of an array kernel accesses: a record array's or a typed array's elements.
fn span(vm: &mut Vm, base: Value) -> Option<Span> {
    // A double backing first: `array_storage_span` treats it as no span, and reads one only by
    // widening it for good.
    if let Some((words, readable, writable)) = vm.array_double_span(base) {
        return Some(Span {
            base,
            values: words.as_ptr().cast(),
            readable,
            writable,
            typed: None,
            double: true,
        });
    }
    if let Some((values, readable, writable)) = vm.array_storage_span(base) {
        return Some(Span {
            base,
            values: values.as_ptr(),
            readable,
            writable,
            typed: None,
            double: false,
        });
    }
    let typed = vm.typed_array_span(base)?;
    let writable = if typed.writable { typed.length } else { 0 };
    Some(Span {
        base,
        values: typed.first.cast(),
        readable: typed.length,
        writable,
        typed: Some((typed.kind, typed.store)),
        double: false,
    })
}
