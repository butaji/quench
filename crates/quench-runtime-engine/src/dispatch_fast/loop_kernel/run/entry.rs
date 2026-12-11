//! A run's entry: the facts read from the registers and the VM before its first chunk (the
//! affine firsts and steps, the trip count, the scalars, the spans, the limit and the chunk length).
use super::super::shape::{NodeOp, Scalar, Shape, Store, StoreValue};
use super::state::Span;
use super::trips::{Hazard, fits, hazard, trip_count};
use super::*;
use crate::compiled::tier_policy::KERNEL_MIN_TRIP;
use crate::dispatch_fast::capture_read_value;
#[allow(unused_imports)]
use crate::ext_traits::*;

impl LoopKernel {
    /// The run's entry facts, or `None` where the kernel runs nothing.
    /// Every slot the shape uses is written here or by the run before it is read; the rest
    /// keep what an earlier run left and are never read.
    pub(super) fn enter(
        &self,
        cx: *mut LaneContext,
        r: Registers,
        state: &mut State,
    ) -> Option<()> {
        let shape = &self.shape;
        state.chunk = CHUNK;
        state.carried_scalar = false;
        self.affines(r, state)?;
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
        self.enter_spans(cx, r, state)?;
        state.limit = self.limit(state)?;
        let (chunk, carried) = self.chunk_plan(state)?;
        state.carried_scalar = carried;
        state.chunk = chunk;
        Some(())
    }

    fn enter_spans(&self, cx: *mut LaneContext, r: Registers, state: &mut State) -> Option<()> {
        // SAFETY: the running VM; the spans stay valid while the run calls and allocates nothing.
        let vm = unsafe { vm(cx) };
        for (slot, &register) in self.shape.bases.iter().enumerate() {
            state.spans[slot] = span(vm, r.get(register))?;
        }
        self.immediate_stores_valid(state)
    }

    fn immediate_stores_valid(&self, state: &State) -> Option<()> {
        let valid = self.shape.stores.iter().all(|store| match store.value {
            StoreValue::Immediate(_) => {
                let s = state.spans[usize::from(store.base)];
                s.typed.is_none() && !s.double
            }
            StoreValue::Number(_) => true,
        });
        valid.then_some(())
    }

    /// The affine values' first iterations and steps at entry.
    fn affines(&self, r: Registers, state: &mut State) -> Option<()> {
        for (slot, affine) in self.shape.affines.iter().enumerate() {
            state.firsts[slot] =
                i64::from(r.get(affine.register).as_int()?) + i64::from(affine.offset);
            state.steps[slot] = stride(affine.step, r)?;
        }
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
                    capture_read_value(cx, depth, slot)?.as_number()?
                }
                Scalar::Length { register, atom } => length_scalar(cx, r.get(register), atom)?,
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

    /// The chunk length and carried-scalar flag across all stores of the loop.
    fn chunk_plan(&self, state: &State) -> Option<(usize, bool)> {
        let mut chunk = CHUNK;
        let mut carried = false;
        for (n, store) in self.shape.stores.iter().enumerate() {
            let (next, store_carried) = self.store_chunk(state, n, store)?;
            chunk = chunk.min(next);
            carried |= store_carried;
        }
        if carried && (!self.shape.phis.is_empty() || !self.shape.temps.is_empty()) {
            return None;
        }
        Some((chunk, carried))
    }

    /// The chunk length store `n` of the shape imposes; `None` where it cannot be committed by chunks.
    fn store_chunk(&self, state: &State, n: usize, store: &Store) -> Option<(usize, bool)> {
        let stored = state.spans[usize::from(store.base)].base;
        // Two stores into one array through two registers would commit out of order.
        // Stores through one register were proved disjoint (`disjoint_stores`).
        let shared_record = self.shape.stores[..n].iter().any(|other| {
            other.base != store.base && state.spans[usize::from(other.base)].base == stored
        });
        if shared_record || shares_typed_buffer(&self.shape, state, store) {
            return None;
        }
        self.load_chunk(state, store, stored)
    }

    /// The chunk plan the loads of a stored array impose: `None` where a load strides
    /// differently or overlaps at zero distance.
    fn load_chunk(&self, state: &State, store: &Store, stored: Value) -> Option<(usize, bool)> {
        let shape = &self.shape;
        let step = state.steps[usize::from(store.index)];
        let mut chunk = CHUNK;
        let mut carried = false;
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
            match hazard(distance, step, order < store.order)? {
                Hazard::Chunk(c) => chunk = chunk.min(c),
                Hazard::CarriedScalar => carried = true,
            }
        }
        Some((chunk, carried))
    }
}

/// The entry value of `base.atom` for a `Scalar::Length`: the length of an array or a string or a
/// typed array, or else an own data field read once.
fn length_scalar(cx: *mut LaneContext, base: Value, atom: u32) -> Option<f64> {
    // SAFETY: the running VM.
    let vm = unsafe { vm(cx) };
    // Another name is an own data field of a plain object, read once: the body calls
    // nothing and stores only elements, so the field holds for the whole run.
    let length = if atom == vm.atom.length {
        vm.own_length(base)
            .or_else(|| vm.typed_array_geometry_read(base, atom))
    } else {
        None
    };
    match length {
        Some(length) => length.as_number(),
        None => {
            let cache = vm.own_data_field_hint::<false>(base, atom)?;
            vm.record_field_entry_hit(cache, base)?.as_number()
        }
    }
}

/// Whether the typed array `store` writes has a buffer another view of the run reads.
fn shares_typed_buffer(shape: &Shape, state: &State, store: &Store) -> bool {
    let span = state.spans[usize::from(store.base)];
    let Some((_, bytes)) = span.typed else {
        return false;
    };
    let shared = |other: &Span| {
        other.base != span.base && other.typed.is_some_and(|(_, view)| overlaps(bytes, view))
    };
    state.spans[..shape.bases.len()].iter().any(shared)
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
            holes_writable: false,
        });
    }
    if let Some((values, readable, writable)) = vm.array_storage_span(base) {
        let holes_writable = writable > 0 && vm.array_holes_writable(base);
        return Some(Span {
            base,
            values: values.as_ptr(),
            readable,
            writable,
            typed: None,
            double: false,
            holes_writable,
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
        holes_writable: false,
    })
}
