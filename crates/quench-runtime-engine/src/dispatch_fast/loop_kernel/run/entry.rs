//! A run's entry: the facts read from the registers and the VM before its first chunk (the
//! affine firsts and steps, the trip count, the scalars, the spans, the limit and the chunk length).
use super::super::shape::{NodeOp, Scalar, Shape, Store, StoreValue};
use super::state::Span;
use super::trips::{Hazard, fits, hazard, trip_count};
use super::*;
use crate::compiled::tier_policy::KERNEL_MIN_TRIP;
use crate::dispatch_fast::capture_read_value;

impl LoopKernel {
    /// The run's entry facts, or `None` where the kernel runs nothing.
    /// Every slot the shape uses is written here or by the run before it is read; the rest
    /// keep what an earlier run left and are never read.
    pub(super) fn enter(&self, cx: *mut LaneContext, r: Registers, state: &mut State) -> Option<()> {
        let shape = &self.shape;
        if shape.header_guard.is_some_and(|g| !guard_allows(cx, r, g)) {
            state.chunk = DECLINE_COUNTED;
            return None;
        }
        (state.chunk, state.carried_scalar) = (CHUNK, false);
        self.affines(r, state)?;
        let (int32_trips, scalar_floats) = (self.int32_trips(r)?, self.scalars(cx, state, r)?);
        let (start, step, bound) = (
            state.firsts[usize::from(shape.counter)] as f64,
            state.steps[usize::from(shape.counter)] as f64,
            state.scalars[usize::from(shape.bound)],
        );
        state.trip = trip_count(start, step, shape.relation, bound).min(int32_trips);
        if state.trip < KERNEL_MIN_TRIP {
            self.note_decline();
            state.chunk = DECLINE_COUNTED;
            return None;
        }
        let phi_floats = self.entry_phis(r, state)?;
        self.entry_spans(cx, r, state)?;
        check_exact_floats(shape, state, scalar_floats, phi_floats)?;
        self.prepare_direct_stores(r, state)?;
        state.limit = self.limit(state)?;
        (state.chunk, state.carried_scalar) = self.chunk_plan(state)?;
        Some(())
    }

    fn prepare_direct_stores(&self, r: Registers, state: &mut State) -> Option<()> {
        for (idx, store) in self.shape.stores.iter().enumerate() {
            let s = state.spans[usize::from(store.base)];
            state.store_words[idx] = match store.value {
                StoreValue::Immediate(bits) => {
                    (s.typed.is_none() && !s.double).then_some(bits)?
                }
                StoreValue::Register(reg) => {
                    let val = r.get(reg);
                    if s.typed.is_none() && !s.double {
                        (!val.is_heap() && val != Value::DELETED).then_some(val.to_bits())?
                    } else {
                        val.as_number()?.to_bits()
                    }
                }
                StoreValue::Number(_) => continue,
            };
        }
        Some(())
    }

    fn entry_phis(&self, r: Registers, state: &mut State) -> Option<u32> {
        let mut phi_floats = 0u32;
        for (slot, &(register, _)) in self.shape.phis.iter().enumerate() {
            let value = r.get(register);
            state.phis[slot] = value.as_number()?;
            if value.as_int().is_none() {
                phi_floats |= 1 << slot;
            }
        }
        Some(phi_floats)
    }

    fn entry_spans(&self, cx: *mut LaneContext, r: Registers, state: &mut State) -> Option<()> {
        // SAFETY: the running VM; the spans stay valid while the run calls and allocates nothing.
        let vm = unsafe { vm(cx) };
        for (slot, &register) in self.shape.bases.iter().enumerate() {
            state.spans[slot] = span(vm, r.get(register))?;
        }
        Some(())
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

    /// The scalars' values at entry and the bitmask of those that are Lua floats (`!is_int`):
    /// constants, unwritten registers, and loop-invariant arithmetic over them.
    fn scalars(&self, cx: *mut LaneContext, state: &mut State, r: Registers) -> Option<u32> {
        let mut float_mask = 0u32;
        for (slot, scalar) in self.shape.scalars.iter().enumerate() {
            let (value, is_float) = match *scalar {
                Scalar::Const(value) => (value, false),
                Scalar::FloatConst(value) => (value, true),
                Scalar::Register(register) => scalar_number(r.get(register))?,
                Scalar::Capture(imm) => {
                    let (depth, cap_slot) = (
                        ImmediateLayout::capture_depth(imm),
                        ImmediateLayout::capture_slot(imm),
                    );
                    scalar_number(capture_read_value(cx, depth, cap_slot)?)?
                }
                Scalar::Length { register, atom } => length_scalar(cx, r.get(register), atom)?,
                Scalar::Computed { op, a, b } => (
                    apply(
                        op,
                        state.scalars[usize::from(a)],
                        state.scalars[usize::from(b)],
                    ),
                    exact_arith_is_float(
                        op,
                        (float_mask >> a) & 1 != 0,
                        (float_mask >> b) & 1 != 0,
                    ),
                ),
            };
            state.scalars[slot] = value;
            if is_float {
                float_mask |= 1 << slot;
            }
        }
        Some(float_mask)
    }

    /// The iterations every access stays in bounds for, at most the trip count.
    fn limit(&self, state: &State) -> Option<u64> {
        let shape = &self.shape;
        let mut limit = state.trip;
        for node in &shape.nodes {
            if let NodeOp::Load { base, index } = node.op {
                let span = state.spans[usize::from(base)];
                let step = state.steps[usize::from(index)];
                limit = limit.min(fits(
                    state.firsts[usize::from(index)] - span.origin,
                    step,
                    span.readable,
                ));
            }
        }
        for store in &shape.stores {
            let span = state.spans[usize::from(store.base)];
            let step = state.steps[usize::from(store.index)];
            limit = limit.min(fits(
                state.firsts[usize::from(store.index)] - span.origin,
                step,
                span.writable,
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
        if carried
            && (!self.shape.phis.is_empty()
                || !self.shape.temps.is_empty()
                || !self.shape.bailouts.is_empty())
        {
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
fn length_scalar(cx: *mut LaneContext, base: Value, atom: u32) -> Option<(f64, bool)> {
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
        Some(length) => scalar_number(length),
        None => {
            let cache = vm.own_data_field_hint::<false>(base, atom)?;
            scalar_number(vm.record_field_entry_hit(cache, base)?)
        }
    }
}

#[inline]
fn check_exact_floats(shape: &Shape, state: &mut State, scalar_floats: u32, phi_floats: u32) -> Option<()> {
    if !shape.exact || (shape.bases.is_empty() && state.exact_ok == (scalar_floats, phi_floats)) {
        return Some(());
    }
    exact_floats_sound(shape, state, scalar_floats, phi_floats).then_some(())?;
    if shape.bases.is_empty() {
        state.exact_ok = (scalar_floats, phi_floats);
    }
    Some(())
}

#[inline]
fn guard_allows(cx: *mut LaneContext, r: Registers, guard: super::super::shape::HeaderGuard) -> bool {
    // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane run.
    let vm = unsafe { vm(cx) };
    vm.truthy_under(r.get(guard.register), guard.truth) == guard.continue_when_truthy
}

#[inline(always)]
fn scalar_number(value: Value) -> Option<(f64, bool)> {
    Some((value.as_number()?, value.as_int().is_none()))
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
    if let Some((words, readable, writable, origin)) = vm.array_double_span(base) {
        return Some(Span {
            base, values: words.as_ptr().cast(), readable, writable,
            typed: None, double: true, holes_writable: false, origin,
        });
    }
    if let Some((values, readable, writable, origin)) = vm.array_storage_span(base) {
        let holes_writable = writable > 0 && vm.array_holes_writable(base);
        return Some(Span {
            base, values: values.as_ptr(), readable, writable,
            typed: None, double: false, holes_writable, origin,
        });
    }
    let typed = vm.typed_array_span(base)?;
    let writable = if typed.writable { typed.length } else { 0 };
    Some(Span {
        base, values: typed.first.cast(), readable: typed.length, writable,
        typed: Some((typed.kind, typed.store)), double: false, holes_writable: false, origin: 0,
    })
}

fn exact_floats_sound(shape: &Shape, state: &State, scalar_floats: u32, phi_floats: u32) -> bool {
    if !exact_scalars_sound(shape, scalar_floats) {
        return false;
    }
    let Some(node_floats) = node_floats_mask(shape, state, scalar_floats, phi_floats) else {
        return false;
    };
    let check = |arg: super::super::shape::Arg| {
        exact_arg_is_float(arg, scalar_floats, phi_floats, node_floats)
    };
    shape.phis.iter().all(|&(_, arg)| check(arg))
        && shape.temps.iter().all(|&(_, arg)| check(arg))
        && shape.stores.iter().all(|store| match store.value {
            StoreValue::Number(arg) => check(arg),
            StoreValue::Immediate(_) | StoreValue::Register(_) => true,
        })
}

fn exact_scalars_sound(shape: &Shape, scalar_floats: u32) -> bool {
    shape.scalars.iter().enumerate().all(|(slot, scalar)| {
        !matches!(scalar, Scalar::Computed { .. }) || (scalar_floats >> slot) & 1 != 0
    })
}

fn node_floats_mask(
    shape: &Shape,
    state: &State,
    scalar_floats: u32,
    phi_floats: u32,
) -> Option<u128> {
    let mut node_floats = 0u128;
    for (id, node) in shape.nodes.iter().enumerate() {
        if node.dead || node.hoisted {
            continue;
        }
        let is_float = match node.op {
            NodeOp::Load { base, .. } => state.spans[usize::from(base)].double,
            NodeOp::Iota { .. } => false,
            op => exact_node_op_float(
                op,
                exact_arg_is_float(node.a, scalar_floats, phi_floats, node_floats),
                exact_arg_is_float(node.b, scalar_floats, phi_floats, node_floats),
            )?,
        };
        if is_float {
            node_floats |= 1 << id;
        }
    }
    Some(node_floats)
}

#[inline(always)]
fn exact_node_op_float(op: NodeOp, left: bool, right: bool) -> Option<bool> {
    use quench_runtime::staged::BinaryClass;
    use quench_runtime::vm::operations::NumberArithmetic;
    match op {
        NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Divide)) => Some(true),
        NodeOp::Number(BinaryClass::Arithmetic(
            NumberArithmetic::Add | NumberArithmetic::Subtract | NumberArithmetic::Multiply,
        )) => (left || right).then_some(true),
        _ => None,
    }
}

#[inline(always)]
fn exact_arith_is_float(op: NodeOp, left: bool, right: bool) -> bool {
    exact_node_op_float(op, left, right).unwrap_or(false)
}

#[inline(always)]
fn exact_arg_is_float(
    arg: super::super::shape::Arg,
    scalar_floats: u32,
    phi_floats: u32,
    node_floats: u128,
) -> bool {
    use super::super::shape::Arg;
    match arg {
        Arg::Col(id) => (node_floats >> id) & 1 != 0,
        Arg::Phi(slot) => (phi_floats >> slot) & 1 != 0,
        Arg::Scalar(slot) => (scalar_floats >> slot) & 1 != 0,
        Arg::Affine(_) => false,
    }
}
