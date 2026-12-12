//! Running a loop kernel: entry facts, the trip count, chunks of columns, the scalar pass
//! over recurrences, the chunk's stores, and the registers written back.
use super::shape::{Arg, NodeOp, Stride};
use super::typed;
use super::*;
use quench_runtime::tier_surface::TypedArrayKind;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

mod carried;
mod entry;
mod ops;
pub(crate) mod state;
mod store;
mod trips;

use ops::{Column, operate};
pub(crate) use ops::{apply, arith, compare_bool};
pub(crate) use quench_runtime::staged::value::safe_int32;
pub(crate) use state::State;
pub use state::StateOps1;

/// Iterations per chunk: each column holds this many f64s.
pub(crate) const CHUNK: usize = 256;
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
            unsafe { (*self.state.get()).get_or_insert_with(|| Box::new(State::EMPTY)) };
        let Some(()) = self.enter(cx, r, state) else {
            // Every declined entry counts, whatever declined it: a loop whose kernel never enters
            // stands down (`KERNEL_SHORT_DECLINES`) rather than trying again at each iteration's head.
            if state.chunk != DECLINE_COUNTED {
                self.note_decline();
            }
            return false;
        };
        // SAFETY: the kernel's scratch, used by one run at a time.
        let scratch = unsafe { &mut *self.scratch.get() };
        let columns = self.recurrence.columns(&self.shape) * CHUNK;
        if scratch.len() < columns {
            scratch.resize(columns, 0.0);
        }
        let (done, bailed) = self.chunks(state, scratch, cx, ip);
        if done == 0 {
            if bailed {
                self.note_decline();
            }
            return false;
        }
        let earned = done.min(u64::from(MAX_KERNEL_CREDITS)) as u32;
        self.credits
            .set(self.credits.get().saturating_add(earned).min(MAX_KERNEL_CREDITS));
        self.declines.set(0);
        // The work clock counts the iterations the kernel ran in place of the records.
        quench_runtime::clock::charge_work(done * WORK_PER_ITERATION);
        self.write_back(state, r, done);
        true
    }

    /// The run's chunks from its first iteration, until the limit, a bailout, the run's safepoint,
    /// or a chunk the kernel does not compute: `(done, bailed)`.
    fn chunks(
        &self,
        state: &mut State,
        scratch: &mut [f64],
        cx: *mut LaneContext,
        ip: Ip,
    ) -> (u64, bool) {
        let mut done = 0u64;
        let mut bailed_out = false;
        while done < state.limit {
            let len = (state.limit - done).min(state.chunk as u64) as usize;
            let (ran, ok, bailed) = if state.carried_scalar {
                let (r, o) = self.carried_chunk(state, done, len);
                (r, o, false)
            } else {
                self.chunk(state, scratch, done, len)
            };
            done += ran as u64;
            if !ok {
                // SAFETY: `cx` is the running lane's context, whose base holds `ip`.
                self.stand_down(unsafe { (*cx).base }, ip);
                break;
            }
            if bailed {
                bailed_out = true;
                break;
            }
            if script_below_floor(cx) {
                break;
            }
        }
        (done, bailed_out)
    }

    fn no_column_inputs(&self) -> bool {
        self.shape.loads.is_empty()
            && self.shape.stores.is_empty()
            && self.recurrence.reg_only()
            && self.shape.temps.iter().all(|&(_, arg)| !matches!(arg, Arg::Col(_)))
    }

    /// Scans `0..len` for the earliest bailout on non-phi loops.
    fn bailout_prefix(&self, state: &State, scratch: &[f64], done: u64, len: usize) -> usize {
        for k in 0..len {
            let hit = self.shape.bailouts.iter().any(|b| {
                let a = self.value(state, scratch, b.a, k, done);
                let rhs = self.value(state, scratch, b.b, k, done);
                compare_bool(b.relation, a, rhs)
            });
            if hit {
                return k;
            }
        }
        len
    }

    /// One chunk of `len` iterations from iteration `done`: `(ran, ok, bailed)`.
    fn chunk(&self, state: &mut State, scratch: &mut [f64], done: u64, len: usize) -> (usize, bool, bool) {
        if !self.no_column_inputs() && !self.columns(state, scratch, done, len) {
            return (0, false, false);
        }
        let phis = self.shape.phis.len();
        let iotas = super::recur::Iotas {
            firsts: &state.firsts,
            steps: &state.steps,
            done,
        };
        let mut ran = self
            .recurrence
            .run(&mut state.phis[..phis], &state.scalars, scratch, len, iotas);
        if !self.shape.bailouts.is_empty() && self.shape.phis.is_empty() {
            ran = self.bailout_prefix(state, scratch, done, ran);
        }
        if ran == 0 {
            return (0, true, true);
        }
        for &id in self.recurrence.side() {
            self.operator_column(state, scratch, usize::from(id), ran);
        }
        if !self.stores_present(state, done, ran) {
            return (0, false, false);
        }
        self.commit(state, scratch, done, ran);
        self.finals(state, scratch, done, ran);
        (ran, true, ran < len)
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
                NodeOp::Number(_) => {}
            }
        }
        self.operators(state, scratch, len);
        numbers
    }

    /// The operators that read no recurrence, in node order: each a column of its own (`columns`).
    fn operators(&self, state: &State, scratch: &mut [f64], len: usize) {
        for (id, node) in self.shape.nodes.iter().enumerate() {
            if node.op.is_operator()
                && !node.seq
                && !node.hoisted
                && !node.dead
                && !self.recurrence.unread_column(id)
            {
                self.operator_column(state, scratch, id, len);
            }
        }
    }

    /// Node `id`'s operator over the columns and scalars it reads. A lagged recurrence before
    /// its lag reads the values at entry (`lagged`).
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
        let head = self
            .lagged_depth(node.a)
            .max(self.lagged_depth(node.b))
            .min(len);
        // SAFETY: as above.
        let out = unsafe { std::slice::from_raw_parts_mut(base.add(id * CHUNK), len) };
        let mut operate_range = |from: usize, to: usize| {
            operate(
                node.op,
                &mut out[from..to],
                column(node.a, from, to),
                column(node.b, from, to),
            )
        };
        for k in 0..head {
            operate_range(k, k + 1);
        }
        operate_range(head, len);
    }

    /// How many iterations late operand `arg` reads a column: a lagged recurrence's depth, else none.
    fn lagged_depth(&self, arg: Arg) -> usize {
        if let Arg::Phi(p) = arg {
            self.lagged(p).1
        } else {
            0
        }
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
        let first = self.index(state, index, done) - span.origin;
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
            r.set(register, Value::integer((entry + step * done as i64) as i32));
        }
        for (slot, &(register, _)) in shape.phis.iter().chain(&shape.temps).enumerate() {
            let value = if shape.exact {
                Value::from_float_bits64(state.finals[slot].to_bits())
            } else {
                Value::number(state.finals[slot])
            };
            r.set(register, value);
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
