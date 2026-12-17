//! Native printing of residual functions (Cranelift JIT). A definition that `select` admits is
//! compiled to machine code over raw `i64`s (`emit`); its printed closure body stays in place as
//! the fallback, and its entry (`entry`) is what the closure world calls. Native bodies call each
//! other directly, so a value crosses from words to integers once, at the closure-world entry.

mod emit;
mod entry;
pub mod select;
#[cfg(test)]
mod tests;

use std::any::Any;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{FuncRef, Function};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::FunctionBuilderContext;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use rustc_hash::FxHashMap;

use crate::repr::word::Boxed;
use crate::residual::exec::{Func, Node};
use crate::term::{Store, Sym, T};
use select::Candidate;

/// The entry's type: argument words in, the boxed result out, `1` when the result is set.
type EntryFn = unsafe extern "C" fn(*const u64, *mut u64) -> i32;

/// Compiles the admitted definitions and wires their printed bodies to the native entries.
/// `defs` are the residual's `(define name (fn params body))` terms, `index` the function index
/// of each name. Returns the machine code (kept alive with the program) and how many compiled.
pub fn attach(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>, funcs: &mut [Option<Func>]) -> Result<(Box<dyn Any>, usize), String> {
    let (cands, slots) = candidates(store, defs, index)?;
    let chosen: Vec<usize> = select::select(store, &cands);
    let mut module = new_module()?;
    let ids = declare(&mut module, &cands, &chosen)?;
    let entries = define_all(store, &mut module, &cands, &chosen, &ids)?;
    module.finalize_definitions().map_err(|e| e.to_string())?;
    for (&i, entry) in chosen.iter().zip(entries) {
        // SAFETY: the module owns the finalized code until it is dropped with the returned box,
        // and the entry was defined with the signature of `EntryFn` (see `entry::signature`).
        let f: EntryFn = unsafe { std::mem::transmute::<*const u8, EntryFn>(module.get_finalized_function(entry)) };
        wire(&mut funcs[slots[i] as usize], f);
    }
    Ok((Box::new(module), chosen.len()))
}

/// The definitions, and the function index each one is printed to.
fn candidates(store: &Store, defs: &[T], index: &FxHashMap<Sym, u32>) -> Result<(Vec<Candidate>, Vec<u32>), String> {
    let mut cands = Vec::with_capacity(defs.len());
    let mut slots = Vec::with_capacity(defs.len());
    for &d in defs {
        let [_, name, f] = store.items(d).ok_or("not a definition")? else { return Err("not a definition".into()) };
        let name = store.as_sym(*name).ok_or("definition name")?;
        let [_, params, body] = store.items(*f).ok_or("definition is not a fn")? else { return Err("definition is not a fn".into()) };
        // A variadic definition takes its arguments as a list: it prints as closures only.
        let Some(items) = store.items(*params) else { continue };
        let params = items.iter().map(|&p| store.as_sym(p).ok_or("fn param")).collect::<Result<_, _>>()?;
        cands.push(Candidate { name, params, body: *body });
        slots.push(index[&name]);
    }
    Ok((cands, slots))
}

fn new_module() -> Result<JITModule, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    Ok(JITModule::new(JITBuilder::with_isa(isa, default_libcall_names())))
}

/// Declares every admitted body, so the bodies can call one another.
fn declare(module: &mut JITModule, cands: &[Candidate], chosen: &[usize]) -> Result<FxHashMap<Sym, FuncId>, String> {
    let mut ids = FxHashMap::default();
    for &i in chosen {
        let sig = entry::body_signature(cands[i].params.len());
        let id = module.declare_function(&format!("body{i}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
        ids.insert(cands[i].name, id);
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
fn define_all(store: &Store, module: &mut JITModule, cands: &[Candidate], chosen: &[usize], ids: &FxHashMap<Sym, FuncId>) -> Result<Vec<FuncId>, String> {
    let mut cx = Lowering { ctx: module.make_context(), fb_ctx: FunctionBuilderContext::new(), config: module.target_config() };
    chosen.iter().map(|&i| define_one(store, module, &mut cx, &cands[i], ids)).collect()
}

/// Defines one admitted body, then its entry.
fn define_one(store: &Store, module: &mut JITModule, cx: &mut Lowering, d: &Candidate, ids: &FxHashMap<Sym, FuncId>) -> Result<FuncId, String> {
    let body = ids[&d.name];
    cx.ctx.func.signature = entry::body_signature(d.params.len());
    let refs = declare_refs(module, &mut cx.ctx.func, ids);
    emit::define(store, &mut cx.ctx.func, &mut cx.fb_ctx, cx.config, &refs, d.name, &d.params, d.body);
    module.define_function(body, &mut cx.ctx).map_err(|e| format!("{e:?}"))?;
    module.clear_context(&mut cx.ctx);
    define_entry(module, cx, body, d.params.len())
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

fn declare_refs(module: &mut JITModule, func: &mut Function, ids: &FxHashMap<Sym, FuncId>) -> FxHashMap<Sym, FuncRef> {
    ids.iter().map(|(&name, &id)| (name, module.declare_func_in_func(id, func))).collect()
}

/// Replaces the body of a printed function with a call of its native entry, falling back to the
/// printed body when the entry declines (an argument that is not an integer, or a result that
/// does not fit a word).
fn wire(slot: &mut Option<Func>, entry: EntryFn) {
    let Some(f) = slot.take() else { return };
    let Func { params, variadic, captures, slots, body: fallback, label } = f;
    let label = if label.is_empty() { label } else { format!("[native] {label}") };
    let body: Node = Box::new(move |prog, st, base| {
        let mut out = 0u64;
        // SAFETY: the arguments are this frame's `params` words, and `out` is a local word.
        let ok = unsafe { entry(st.stack[base..base + params].as_ptr().cast::<u64>(), &mut out) };
        if ok != 0 { Ok(Boxed::from_bits(out)) } else { fallback(prog, st, base) }
    });
    *slot = Some(Func { params, variadic, captures, slots, body, label });
}
