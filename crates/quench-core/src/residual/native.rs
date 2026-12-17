//! Native printing of residual functions (Cranelift JIT). A definition that `select` admits is
//! compiled to machine code over words (`emit`): its printed closure body stays in place as the
//! fallback, and its entry (`entry`) is what the closure world calls. Native bodies call each
//! other directly; rows are called through the row helper (`helpers`).

mod arith;
mod emit;
mod entry;
mod helpers;
pub mod select;
mod words;
#[cfg(test)]
mod tests;

use std::any::Any;

use cranelift_codegen::Context;
use cranelift_codegen::ir::Function;
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::FunctionBuilderContext;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use rustc_hash::FxHashMap;

use crate::heap::Heap;
use crate::repr::word::Boxed;
use crate::residual::compile::Lifted;
use crate::residual::exec::{Func, Node};
use crate::term::{Store, Sym, T};
use emit::Refs;
use helpers::Ctx;
use select::Candidate;
use words::Words;

/// The entry's type: the context, argument words, the result word's slot; `1` when the result is set.
type EntryFn = unsafe extern "C" fn(*mut Ctx, *const u64, *mut u64) -> i32;

/// Compiles the admitted definitions and lifted closures, and wires their printed bodies to the
/// native entries. `defs` are the residual's `(define name (fn params body))` terms, `index` the
/// function index of each name, `lifted` the printed closures. Atom words made for the code are
/// pushed to `roots`. Returns the machine code (kept alive with the program) and how many compiled.
pub fn attach(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, funcs: &mut [Option<Func>], heap: &mut Heap, roots: &mut Vec<Boxed>, lifted: &[Lifted]) -> Result<(Box<dyn Any>, usize), String> {
    let (cands, slots) = candidates(store, defs, index, lifted)?;
    let defined: Vec<Sym> = cands.iter().filter_map(|c| c.name).collect();
    let chosen: Vec<usize> = select::select(store, &cands, &defined).into_iter().filter(|&i| select::worth_compiling(store, &cands[i])).collect();
    if chosen.is_empty() {
        return Ok((Box::new(()), 0));
    }
    let mut module = new_module()?;
    let ids = declare(&mut module, &cands, &chosen)?;
    let row = module.declare_function(helpers::ROW_CALL, Linkage::Import, &helpers::row_call_signature()).map_err(|e| e.to_string())?;
    let entries = define_all(Words { store, heap, roots }, &mut module, &cands, &chosen, &ids, row, &defined)?;
    module.finalize_definitions().map_err(|e| e.to_string())?;
    for (&i, entry) in chosen.iter().zip(entries) {
        // SAFETY: the module owns the finalized code until it is dropped with the returned box,
        // and the entry was defined with the signature of `EntryFn` (see `entry::signature`).
        let f: EntryFn = unsafe { std::mem::transmute::<*const u8, EntryFn>(module.get_finalized_function(entry)) };
        wire(&mut funcs[slots[i] as usize], f, cands[i].params.len());
    }
    Ok((Box::new(module), chosen.len()))
}

/// The candidates (named definitions, then lifted closures), and the function index each prints to.
fn candidates(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, lifted: &[Lifted]) -> Result<(Vec<Candidate>, Vec<u32>), String> {
    let mut cands = Vec::with_capacity(defs.len() + lifted.len());
    let mut slots = Vec::with_capacity(defs.len() + lifted.len());
    for &d in defs {
        let [_, name, f] = store.items(d).ok_or("not a definition")? else { return Err("not a definition".into()) };
        let name = store.as_sym(*name).ok_or("definition name")?;
        let [_, params, body] = store.items(*f).ok_or("definition is not a fn")? else { return Err("definition is not a fn".into()) };
        // A variadic definition takes its arguments as a list: it prints as closures only.
        let Some(items) = store.items(*params) else { continue };
        let params = items.iter().map(|&p| store.as_sym(p).ok_or("fn param")).collect::<Result<_, _>>()?;
        cands.push(Candidate { name: Some(name), params, body: *body });
        slots.push(index[&name]);
    }
    for l in lifted {
        cands.push(Candidate { name: None, params: l.params.iter().chain(&l.captured).copied().collect(), body: l.body });
        slots.push(l.index);
    }
    Ok((cands, slots))
}

fn new_module() -> Result<JITModule, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
    builder.symbol(helpers::ROW_CALL, helpers::row_call_address());
    Ok(JITModule::new(builder))
}

/// Declares every admitted body (by candidate index), so the bodies can call one another.
fn declare(module: &mut JITModule, cands: &[Candidate], chosen: &[usize]) -> Result<FxHashMap<usize, FuncId>, String> {
    let mut ids = FxHashMap::default();
    for &i in chosen {
        let sig = entry::body_signature(cands[i].params.len());
        let id = module.declare_function(&format!("body{i}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
        ids.insert(i, id);
    }
    Ok(ids)
}

/// The compile state shared by every definition: one context, one builder context, the target.
struct Lowering {
    ctx: Context,
    fb_ctx: FunctionBuilderContext,
    config: TargetFrontendConfig,
}

/// Defines each admitted body and its entry; returns the entries' ids, in `chosen` order.
fn define_all(mut words: Words, module: &mut JITModule, cands: &[Candidate], chosen: &[usize], ids: &FxHashMap<usize, FuncId>, row: FuncId, named: &[Sym]) -> Result<Vec<FuncId>, String> {
    let mut cx = Lowering { ctx: module.make_context(), fb_ctx: FunctionBuilderContext::new(), config: module.target_config() };
    let mut out = Vec::with_capacity(chosen.len());
    for &i in chosen {
        let (id, next) = define_one(words, module, &mut cx, cands, i, ids, row, named)?;
        out.push(id);
        words = next;
    }
    Ok(out)
}

/// Defines candidate `i`'s body, then its entry.
fn define_one<'a>(words: Words<'a>, module: &mut JITModule, cx: &mut Lowering, cands: &[Candidate], i: usize, ids: &FxHashMap<usize, FuncId>, row: FuncId, named: &[Sym]) -> Result<(FuncId, Words<'a>), String> {
    let d = &cands[i];
    let store = words.store;
    let body = ids[&i];
    cx.ctx.func.signature = entry::body_signature(d.params.len());
    let refs = declare_refs(module, &mut cx.ctx.func, store, d, cands, ids, row, named);
    let words = emit::define(words, &mut cx.ctx.func, &mut cx.fb_ctx, cx.config, &refs, d.name, &d.params, d.body);
    module.define_function(body, &mut cx.ctx).map_err(|e| format!("{e:?}"))?;
    module.clear_context(&mut cx.ctx);
    Ok((define_entry(module, cx, body, d.params.len())?, words))
}

fn define_entry(module: &mut JITModule, cx: &mut Lowering, body: FuncId, arity: usize) -> Result<FuncId, String> {
    cx.ctx.func.signature = entry::signature();
    let callee = module.declare_func_in_func(body, &mut cx.ctx.func);
    entry::define(&mut cx.ctx.func, &mut cx.fb_ctx, cx.config, callee, arity);
    let id = module.declare_anonymous_function(&entry::signature()).map_err(|e| e.to_string())?;
    module.define_function(id, &mut cx.ctx).map_err(|e| format!("{e:?}"))?;
    module.clear_context(&mut cx.ctx);
    Ok(id)
}

/// The references a body may call: every named admitted body, and the row helper.
fn declare_refs(module: &mut JITModule, func: &mut Function, store: &Store, d: &Candidate, cands: &[Candidate], ids: &FxHashMap<usize, FuncId>, row: FuncId, named: &[Sym]) -> Refs {
    let mut called = Vec::new();
    callees(store, d.body, &mut called);
    let mut bodies = FxHashMap::default();
    for (&i, &id) in ids {
        if let Some(n) = cands[i].name.filter(|n| called.contains(n)) {
            bodies.insert(n, module.declare_func_in_func(id, func));
        }
    }
    let named = named.iter().copied().filter(|n| called.contains(n)).collect();
    Refs { row: module.declare_func_in_func(row, func), bodies, named }
}

/// The symbols a term names in call position, or anywhere (a superset: only used to declare).
fn callees(store: &Store, t: T, out: &mut Vec<Sym>) {
    let Some(items) = store.items(t) else { return };
    if let Some(s) = items.first().and_then(|&h| store.as_sym(h)) {
        out.push(s);
    }
    for &item in items {
        callees(store, item, out);
    }
}

/// Calls to a native entry that fault (deoptimize) before it stops being tried: a function whose
/// calls keep deoptimizing runs as closures from then on, which is never slower than the closures.
const MISS_LIMIT: u32 = 64;

/// Replaces the body of a printed function with a call of its native entry over its `arity`
/// argument words (arguments, then captures), falling back to the printed body when the entry
/// reports a fault.
fn wire(slot: &mut Option<Func>, entry: EntryFn, arity: usize) {
    let Some(f) = slot.take() else { return };
    let Func { params, variadic, captures, slots, body: fallback, label } = f;
    let label = if label.is_empty() { label } else { format!("[native] {label}") };
    let misses = std::cell::Cell::new(0u32);
    let body: Node = Box::new(move |prog, st, base| {
        if misses.get() < MISS_LIMIT {
            let mut out = 0u64;
            let mut ctx = Ctx { heap: &mut st.heap as *mut Heap, fault: 0 };
            // SAFETY: the words are this frame's `arity` words, `out` a local word, and `ctx` the
            // live context the body's rows use (the heap is borrowed for this call only).
            let ok = unsafe { entry(&mut ctx, st.stack[base..base + arity].as_ptr().cast::<u64>(), &mut out) };
            if ok != 0 {
                return Ok(Boxed::from_bits(out));
            }
            misses.set(misses.get() + 1);
        }
        fallback(prog, st, base)
    });
    *slot = Some(Func { params, variadic, captures, slots, body, label });
}
