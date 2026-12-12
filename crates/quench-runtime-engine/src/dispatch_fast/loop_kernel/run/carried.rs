//! Per-iteration scalar execution for kernels with short carried store-to-load dependences
//! (`1 <= behind < MIN_CHUNK`), keeping all bounds and span checks at loop entry.

use super::super::shape::{Arg, MAX_NODES, NodeOp, Store, StoreValue};
use super::*;

impl LoopKernel {
    /// Executes up to `len` iterations sequentially starting at `done`, committing each store
    /// immediately so short loop-carried array reads observe the prior iteration's writes.
    pub(super) fn carried_chunk(
        &self,
        state: &State,
        done: u64,
        len: usize,
    ) -> (usize, bool) {
        if !self.stores_present(state, done, len) {
            return (0, false);
        }
        let mut vals = [0.0f64; MAX_NODES];
        for k in 0..len {
            let iter = done + k as u64;
            if !self.carried_eval_nodes(state, &mut vals, iter) {
                return (k, false);
            }
            for (idx, store) in self.shape.stores.iter().enumerate() {
                self.carried_commit_store(state, &vals, (idx, store), iter);
            }
        }
        (len, true)
    }

    #[inline]
    fn carried_eval_nodes(&self, state: &State, vals: &mut [f64], iter: u64) -> bool {
        for (id, node) in self.shape.nodes.iter().enumerate() {
            if node.dead || node.hoisted {
                continue;
            }
            let val = match node.op {
                NodeOp::Load { base, index } => {
                    let Some(v) = self.carried_load_one(state, base, index, iter) else {
                        return false;
                    };
                    v
                }
                NodeOp::Iota { index } => self.index(state, index, iter) as f64,
                NodeOp::Number(_) => {
                    let a = self.carried_arg(state, vals, node.a, iter);
                    let b = self.carried_arg(state, vals, node.b, iter);
                    apply(node.op, a, b)
                }
            };
            vals[id] = val;
        }
        true
    }

    #[inline]
    fn carried_arg(&self, state: &State, vals: &[f64], arg: Arg, iter: u64) -> f64 {
        match arg {
            Arg::Col(id) => vals[usize::from(id)],
            Arg::Phi(slot) => state.phis[usize::from(slot)],
            Arg::Scalar(slot) => state.scalars[usize::from(slot)],
            Arg::Affine(slot) => self.index(state, slot, iter) as f64,
        }
    }

    #[inline]
    fn carried_load_one(&self, state: &State, base: u8, index: u8, iter: u64) -> Option<f64> {
        let span = state.spans[usize::from(base)];
        let idx = self.index(state, index, iter);
        if let Some((kind, _)) = span.typed {
            let mut out = [0.0f64; 1];
            // SAFETY: `limit` keeps `idx` below the typed span's readable length.
            unsafe { typed::load(kind, span.values.cast(), idx, 0, &mut out) };
            return Some(out[0]);
        }
        if span.double {
            // SAFETY: `limit` keeps `idx` below the double span's readable length.
            let word = unsafe { *span.values.cast::<u64>().add(idx as usize) };
            return (word != Value::DELETED.to_bits()).then_some(f64::from_bits(word));
        }
        // SAFETY: `limit` keeps `idx` below the tagged span's readable length.
        unsafe { *span.values.add(idx as usize) }.as_number()
    }

    #[inline]
    fn carried_commit_store(
        &self,
        state: &State,
        vals: &[f64],
        (store_idx, store): (usize, &Store),
        iter: u64,
    ) {
        let span = state.spans[usize::from(store.base)];
        let idx = (self.index(state, store.index, iter) - span.origin) as isize;
        let val = match store.value {
            StoreValue::Immediate(_) | StoreValue::Register(_)
                if !span.double && span.typed.is_none() =>
            {
                // SAFETY: `limit` keeps `idx` in bounds of the unique tagged record array.
                unsafe { *span.values.offset(idx) = Value::from_bits(state.store_words[store_idx]) };
                return;
            }
            StoreValue::Register(_) => f64::from_bits(state.store_words[store_idx]),
            StoreValue::Immediate(_) => unreachable!("non-tagged immediate store validated at entry"),
            StoreValue::Number(arg) => self.carried_arg(state, vals, arg, iter),
        };
        if let Some((kind, _)) = span.typed {
            // SAFETY: `limit` keeps `idx` below the typed span's writable length.
            unsafe { typed::store(kind, span.values.cast(), idx, 1, std::iter::once(val)) };
        } else if span.double {
            // SAFETY: `limit` keeps `idx` below the double span's writable length.
            unsafe { *span.values.cast::<u64>().offset(idx) = quench_runtime::double_word(val) };
        } else {
            // SAFETY: `limit` keeps `idx` below the unique tagged span's writable length.
            unsafe { *span.values.offset(idx) = Value::number_unpredictable(val) };
        }
    }
}
