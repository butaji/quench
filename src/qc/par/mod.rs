//! `(par-map f xs)`: `(map f xs)` computed on worker threads. QuenchCode is pure, so a call's
//! value depends on its arguments only, and independent calls run anywhere: each worker is a VM
//! of its own, set up as a QuenchCode session is, that loads `f`'s code (its global's definition
//! and the definitions it reads, named by the global and their content hash) and exchanges
//! arguments and results as Blocks data, never heap pointers. Up to `parallel::workers()`
//! threads; a single item, or a single worker, runs inline. The value is the map's: results in
//! input order, and the error of the first failing item in input order.

pub mod data;
pub mod compile;
pub mod defs;
mod pool;
mod worker;
pub mod tests;

use std::sync::Arc;

use crate::block::{Blocks, Ref};
use crate::lib::prim::{Res, arg};
use crate::parallel::{Queue, workers};
use crate::value::Value;
use crate::vm::Vm;

use worker::Code;

/// The primitive's QuenchCode name.
pub const NAME: &str = "par-map";

/// `(par-map f xs)`.
pub(crate) fn par_map(vm: &mut Vm, a: &[Value]) -> Res {
    // SAFETY: in-crate callback callers pass active native arguments from `vm`.
    unsafe { par_map_unchecked(vm, a) }
}

/// Runs the parallel map primitive over raw native arguments.
///
/// # Safety
/// Every heap pointer in `a` must be live and owned by `vm`.
pub unsafe fn par_map_unchecked(vm: &mut Vm, a: &[Value]) -> Res {
    map_on(vm, arg(a, 0), arg(a, 1), workers())
}

/// `(par-map f xs)` on up to `n` workers.
pub(crate) fn map_on(vm: &mut Vm, f: Value, xs: Value, n: usize) -> Res {
    // SAFETY: in-crate callers pass live Values owned by `vm`.
    unsafe { map_on_unchecked(vm, f, xs, n) }
}

/// Maps a raw function Value over a raw list Value.
///
/// # Safety
/// `f`, `xs`, and every heap Value reachable from them must be live and owned by `vm`.
pub unsafe fn map_on_unchecked(vm: &mut Vm, f: Value, xs: Value, n: usize) -> Res {
    let items = vm.items(xs);
    let n = n.min(items.len());
    if n <= 1 || pool::in_worker() {
        return inline(vm, f, &items);
    }
    let code = Arc::new(Code::of(vm, f)?);
    let mut blocks = Blocks::default();
    let refs = items.into_iter().map(|x| data::encode(vm, &mut blocks, x)).collect::<Result<Vec<Ref>, Value>>()?;
    let len = refs.len();
    let (input, queue) = (Arc::new((blocks, refs)), Arc::new(Queue::new(len)));
    let outs = pool::on_workers(n, Arc::new(move |w: &mut worker::Worker| w.run(&code, &input.0, &input.1, &queue)));
    gather(vm, outs, len)
}

/// The map in this VM.
fn inline(vm: &mut Vm, f: Value, items: &[Value]) -> Res {
    let t = vm.table_with(items.len(), 0);
    let r = vm.with_roots(&[t], |vm| {
        items.iter().enumerate().try_for_each(|(i, &x)| {
            let r = vm.call(f, &[x])?.first().copied().unwrap_or(Value::NIL);
            vm.set(t, Value::int(i as i64 + 1), r)
        })
    });
    r.map(|()| t)
}

/// The workers' results as the list of the items', or the first failing item's error.
fn gather(vm: &mut Vm, outs: Vec<Result<worker::Out, String>>, len: usize) -> Res {
    let mut slots: Vec<Option<(&Blocks, Result<Ref, Ref>)>> = vec![None; len];
    for out in &outs {
        let out = out.as_ref().map_err(|e| vm.string(e.as_bytes()))?;
        out.done.iter().for_each(|&(i, r)| slots[i] = Some((&out.blocks, r)));
    }
    let t = vm.table_with(len, 0);
    let r = vm.with_roots(&[t], |vm| {
        slots.into_iter().enumerate().try_for_each(|(i, slot)| {
            // Every item before the first failure was done, unless a worker stopped.
            let (b, r) = slot.ok_or_else(|| vm.string(b"par-map: a worker stopped"))?;
            vm.rooted(|vm, roots| {
                let v = data::decode(vm, roots, b, r.unwrap_or_else(|e| e));
                if r.is_err() {
                    return Err(v);
                }
                vm.set(t, Value::int(i as i64 + 1), v)
            })
        })
    });
    r.map(|()| t)
}
